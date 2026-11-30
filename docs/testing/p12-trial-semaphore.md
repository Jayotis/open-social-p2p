# P12 trial 1a: Semaphore V4

**Status:** run once on 2026-11-30 ([Doc 42](../42-p12-build-plan.md), stage 1). **Decided the same day: OSP's own wrapper, for member reports and confidence registers only ([below](#decision-2026-11-30)).** The trial code is on a branch that is never merged. Only this report is. **As published, the library fails three of the Go conditions:** it downloads files at run time, it panics on malformed input, and one of its dependencies has an open advisory. **With a small adaptation on OSP's side, it meets every one of the speed and memory marks by a wide margin.** The maintainer decides between the options at the end.

## What was tested

[Semaphore V4](https://docs.semaphore.pse.dev/) lets a member prove "I am one of this group's members" without saying which one. Each proof also carries a *nullifier*: a number that is the same every time the same member proves within the same *scope* (one election, say), and different in every other scope. So a second ballot from Alice in the same election is visible as a repeat, but nobody can tell it is Alice. That's what Doc 37 needs for anonymous ballots, confirmations and confidence registers.

- **Library:** `semaphore-protocol` 0.1.0 from [semaphore-protocol/semaphore-rs](https://github.com/semaphore-protocol/semaphore-rs), revision `ccf8186` (2025-10-07), MIT. This is the official V4 port. The older `semaphore-rs` crate on crates.io is a different, V3-era library.
- **Proving files ("zkeys"):** version 4.13.0 from the project's artifact host, fetched once by hand for depths 10, 16 and 20:

  | Depth | Members up to | Size | SHA-256 |
  |---|---|---|---|
  | 10 | 1,024 | 2.4 MB | `f644af67…69a19a` |
  | 16 | 65,536 | 3.4 MB | `948763c7…a1b5` |
  | 20 | 1,048,576 | 3.9 MB | `33f9a067…88c2cc` |

- **Machines:** x86_64 is the desktop (Ryzen 5 3600XT). The arm64 numbers come from a Pixel 3 XL, used as a stand-in until the SBC arrives in December: one static aarch64 binary run under `adb`.
- **Each timing** uses a group of 1,000 members proving at the stated depth, with 5 runs per depth. The cost of a proof depends on the depth, not on how many members are actually in the group.

## The library as published

These were read in the code and then confirmed by the trial:

- **It downloads at run time.** `generate_proof` and `verify_proof` both call `download_zkey`, which fetches the zkey over HTTPS from `snark-artifacts.pse.dev` into the system temp directory whenever the file isn't already there. It checks no hash. A received proof names its own depth, so a stranger's proof can make a node fetch a file. That fails "no downloads at run time", and Doc 37 asks for exactly the opposite.
- **It panics on bad input.** See [Malformed input](#malformed-input).
- **It has two open advisories,** so adding it would turn the workspace's `cargo audit` job red. See [Dependencies](#dependencies-licenses-advisories).
- **It has build and size costs:** the witness calculator needs `protoc` (the Protocol Buffers compiler) at build time. Witness graphs for all 32 depths are compiled in (9.7 MB of source graphs), and the trial binary is 15 MB. The library also prints timing lines to stdout on every proof.

## The adapted version

On the trial branch (`osp-trial-local-zkey`, commit `ebcd630`, kept only in the scratch clone), with three changes:

1. Zkeys are read from a local folder and never fetched. `reqwest` and vendored OpenSSL are gone.
2. `ethers-core`, which the library used only for its `keccak256` function, is replaced by the `sha3` crate. This removes the Ethereum stack and one of the two advisories.
3. Nothing else changed: the same circuits, keys and proof format.

The library's own tests pass, including `test_semaphore_js_proof`, which verifies a proof made by the JavaScript Semaphore library. So the change of hash function changed nothing. The one failing test needs zkeys for all 32 depths, and only three were on disk.

Every timing below ran with the network removed (`unshare -rn`) on x86_64, and with only the pushed files on the phone.

## Speed and memory

| | Depth 10 | Depth 16 | Depth 20 |
|---|---|---|---|
| **x86_64** prove (median) | 48 ms | 66 ms | 72 ms |
| x86_64 verify (median) | 4.7 ms | 5.5 ms | 5.9 ms |
| x86_64 peak memory | 15 MiB | 20 MiB | 21 MiB |
| **arm64 stand-in** prove (median / first) | 242 / 322 ms | 320 / 488 ms | 363 / 390 ms |
| arm64 verify (median) | 10.4 ms | 22.2 ms | 20.7 ms |
| arm64 peak memory | 11 MiB | 17 MiB | 17 MiB |

A proof, as the library's JSON export, is about 1,040 bytes at any depth.

**Building the group** (the membership tree) from scratch, which a node does when it loads a roster:

| Members | x86_64 | arm64 stand-in |
|---|---|---|
| 1,000 | 35 ms | 124 ms |
| 10,000 | 351 ms | 1.25 s |
| 100,000 | 3.2 s | 12.5 s |

Adding one member to a tree that is already built is cheap. The full rebuild matters only when a node starts or receives a new roster.

## Malformed input

The same results on both machines. Nothing hung: every case finished within 13 ms.

| Input | Result |
|---|---|
| A good proof | `true` |
| Message, scope, nullifier or root changed by one | `false` |
| Nullifier equal to the field size, or 2^300 | `false` |
| Proof points all zero | `false` |
| Depth 16 claimed for a depth-10 proof | `false` |
| **Depth 0 or 40** | **panic** (`panic!` in `verify_proof`) |
| **Depth with no zkey on disk** (11) | **panic** (`expect`) |
| **A proof point that isn't on the curve** (one coordinate +1, 2^300, or points swapped) | **panic**: `assert!(is_on_curve)` inside the arkworks code that circom-prover calls, not in Semaphore itself |
| Import: not JSON | error |
| **Import: an empty object, a missing field, a wrong type, a non-number, 9 points** | **panic** (`unwrap`) |
| Prove: depth 33 | error |
| **Prove: an identity not in the group** | **panic** |
| **Prove: depth smaller than the group needs** | **panic** |

The panics in the wrapper are easy to fix: return errors. The panic on points off the curve sits a layer deeper. A wrapper must check each point is on the curve, and in the right subgroup, before calling verify, and keep `catch_unwind` around the call as a backstop.

**Input sizes.** Message and scope must each fit in 32 bytes, or proving panics (the library has a test for this). OSP would pass a hash of the ballot and of the election ID, so it never meets the limit. Doc 37 already asks for the field encoding to be specified.

## Dependencies, licenses, advisories

| | As published | Adapted |
|---|---|---|
| Crates in the lock file | 333 | 298 |
| Open advisories (`cargo audit`) | 2 | 1 |
| Highest minimum Rust version | 1.90 | 1.90 |

- **Licenses:** all are compatible with AGPL-3.0. Almost all are MIT or Apache-2.0. The few others are BSD, ISC, Zlib, CC0 and Unlicense, plus `fastrlp` under MPL-2.0, which is GPL-compatible. `fastrlp` is listed in the lock file but isn't built in either version.
- **Minimum Rust version:** the workspace pins 1.91, and the highest requirement in the tree is 1.90 (`ruint`). The library uses edition 2024, which 1.91 supports.
- **Advisory RUSTSEC-2026-0387, `crypto-bigint` 0.5.5** (timing differences in operations meant to run in constant time): this comes only through `ethers-core`'s secp256k1 code, which Semaphore never uses for secrets. **The adapted version removes it.**
- **Advisory RUSTSEC-2025-0055, `tracing-subscriber` 0.2.25** (user input written to logs can carry terminal escape codes): this comes through `ark-relations` 0.5.1. circom-prover pins arkworks 0.5, and `ark-relations` 0.6.0, which doesn't need it, exists. The harm only applies if that logging layer is installed, and OSP never installs it. It would still fail the CI audit job until upstream moves to arkworks 0.6, or OSP records an audit exception that names the reason.
- **Unmaintained notices** (reported, not failing): `chrono`, `derivative`, `number_prefix`, `paste`.

## Trusted setup

Semaphore proofs are Groth16 proofs. Their zkeys come from a multi-party ceremony that the Semaphore project ran. The keys are safe as long as at least one participant destroyed their secret.

**What could go wrong:** if every participant had kept their secret and they all worked together, they could make proofs of membership for anyone. That would mean votes or confidence entries from people who aren't members. Nobody would be unmasked, since the proofs still reveal nothing about who made them.

**How likely:** it would need all the participants of a public ceremony to collude, and the only payoff is forging ballots in OSP communities. That seems remote for OSP's purposes. But it is a dependency on people outside the project, and Doc 37 asks for the parameters' origin to be recorded. OSP would pin the three hashes above.

## Against the Go conditions

| Condition | As published | Adapted |
|---|---|---|
| Verify ≤ 50 ms on x86_64 | met (≤ 6 ms) | met (≤ 6 ms) |
| Prove ≤ 30 s at depth 16 on arm64 | met (0.3 s) | met (0.3 s) |
| ≤ 1 GiB peak at depth 16 on arm64 | met (17 MiB) | met (17 MiB) |
| No downloads at run time | **not met** | met |
| Licenses compatible | met | met |
| No open advisories | **not met** (2) | **not met** (1, doesn't apply to OSP's use) |
| Malformed input returns errors | **not met** | **not met** until the wrapper below |

## Options for the maintainer

1. **Go, with OSP's own thin wrapper crate (leaning).** A small crate in the workspace builds on circom-prover, `light-poseidon` and `zk-kit-lean-imt` directly, the same pieces the library uses. It would:
   - load only pinned, hash-checked zkeys from local files, and never fetch;
   - return errors everywhere, check proof points before verifying, and keep a `catch_unwind` backstop;
   - compile in only the depths OSP uses, perhaps just 16 and 20, which keeps the binary smaller;
   - record an audit exception for the `tracing-subscriber` advisory, with its reason, until arkworks 0.6 reaches circom-prover.

   This is about the size of one stage-2 part. Stages 7 and 8 would use it.
2. **Go, using the library with patches sent upstream.** This is the same work, but OSP waits on another project's releases and carries a fork until then.
3. **No-go, use one of the alternatives from Doc 42:**
   - RFC 9474 blind signatures, which need several issuers sharing the signing key.
   - Linkable ring signatures over Ristretto, using `curve25519-dalek`, which OSP already has. Their proofs grow with the group size, so they only suit small communities.

   Neither is needed on the numbers: Semaphore is about 100 times faster than the marks.

## Decision, 2026-11-30

**Option 1, OSP's own wrapper** ([Doc 42](../42-p12-build-plan.md), stage 10.0). It is used only for **member reports** (the 24-hour hide threshold) and **confidence registers**. There, the fact that an entry exists is the opinion itself, so it has to be anonymous and still count each member once. In the maintainer's words, there's "no need to patch it later when a large community gets a large group of trolls who look at the code".

**Ballots don't use it.** In the maintainer's election design, ballots are plain anonymous entries and validation is public, under members' own names, on a second ledger. That design was corrected in Docs 26 and 37 on the same day. Which depths to compile in is decided in stage 10's spec.
