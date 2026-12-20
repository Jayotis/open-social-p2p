# ADR 0006: Desktop-first, always-on personal node

**Status:** Accepted (2026-10-21); amended 2026-12-20 ([continuous operation is a permanent assumption](#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)). Supersedes the hosted-node plan in [ADR 0001](0001-home-node-architecture.md) and amends a non-goal in [Vision and principles](../01-vision-and-principles.md).

## Context

ADR 0001 made the phone a thin client of a home node, and planned hosted home nodes so that people without a computer could join. The earlier documents also listed "making a desktop computer mandatory to open a social account" as a non-goal.

On reflection, the home node is not an optional extra. It is the person's gateway to the network: it does the heavy networking, holds their media so the phone doesn't need the storage, keeps their phone's address private, and saves mobile data. A phone without its node would need more data, more storage and more exposure. That is the opposite of the experience this project is trying to offer.

## Options considered

1. **Phone-only accounts through hosted nodes from day one.** Widest audience, but someone must run, fund and moderate hosting for most users, which recreates the central provider this project exists to avoid.
2. **Personal node required; hosted nodes possible later.**
3. **Personal node required permanently.**

## Decision

Option 2.

- **Joining the network means installing the node** on a desktop or a small always-on computer. The node creates the person's identity locally ([ADR 0004](0004-signed-objects-and-ids.md)); there is no central sign-up and no password database. The phone is then paired with the node by QR code.
- **The identity belongs to the person, not the machine.** The identity key is separate from the machine's node key, so it can be backed up and moved to a replacement computer. Backup and recovery must be designed before any public release ([ADR 0009](0009-identity-backup-and-recovery.md)).
- **Always-on is an expected requirement.** The node starts at boot without anyone logging in, reconnects after network failures, and reports its health to the phone. The phone app shows prominently whether the home node is reachable. When it isn't, the phone shows cached content, and posting or fetching waits until the node is back.
- **Uptime rewards itself.** People keep their node running because their own phone depends on it. The network does not award points for uptime.
- **Suitable hardware:** an always-on desktop, a mini PC, or a single-board computer. Builds for 64-bit ARM Linux are planned and need testing. A laptop that travels with its owner is not a suitable home node.
- **The door stays open.** The node software keeps running unchanged on a server, so hosted nodes could be offered later. That would need a new ADR covering who runs them and who pays.

## Consequences

- **Simpler fairness:** every participant has a node, so everyone can host and give back. The phone-only "slow lane" problems in the [critical review](../reviews/2026-10-21-review-of-docs-12-and-13.md) (findings A6 and A7) largely disappear.
- **Narrower audience:** people who own only a phone cannot join at first. This is a deliberate trade-off.
- **Energy:** a desktop left on draws tens of watts; a mini PC or single-board computer draws a few. Setup should recommend low-power hardware.
- **Home connections:** some residential internet plans restrict running servers or cap monthly data. Setup should mention this, and upload limits must be easy to set.
- **Security:** an always-reachable node is a target. It needs hardening, least-privilege file access, and signed automatic updates.
- **Support burden:** people are running their own infrastructure, so installation, updates and recovery must be close to effortless.

## Validation and revisit conditions

- A nontechnical tester installs the node, pairs a phone and uses it for a week without help.
- Node uptime and reconnection behaviour are measured on the maintainer's test machines.
- Revisit if testing shows most interested people have no suitable always-on computer, or once hosted nodes have a credible funding and governance model.

## Amendment (2026-12-20): continuous operation is a permanent assumption

Set by the maintainer on 2026-12-20, after stage 5.6's first results. It makes permanent what this ADR called "an expected requirement", and what was decided piece by piece since (2026-11-12, 2026-11-29, 2026-12-09 and 2026-12-13).

**The assumption.** An OSP home node is designed to stay online continuously. It is network infrastructure, as a router or a small server is, and not a client that connects now and then, as a phone does. The phone is the client: it comes and goes, and its node goes on working without it.

**What follows for design:**

- A design may rely on a node that has joined being online. "Kim's node may be off" isn't a case to design ordinary behaviour around, and isn't recorded as a limit of a feature that lives on her own node.
- A node that is offline is in a fault. Its owner is shown that, as this ADR already asks of the phone app.
- Defaults (storage, CPU, connections) are sized for a small computer that runs all day, every day.
- Nothing here changes who may join, what a node shares, or what anyone learns about another person's node.

**Three kinds of time offline, kept apart:**

| Kind | Examples | What the project owes it |
| --- | --- | --- |
| Ordinary interruptions | A power failure, a network interruption, a restart for an update or maintenance | **Recovery is required.** The node starts again by itself, reconnects, and catches up with nobody's help and nothing lost. These stay in every stage's tests and marks |
| Prolonged time offline | A node switched off or cut off for weeks | **Resilience, tested apart.** What a node and its peers do then is measured in scenarios built for it, after the ordinary behaviour is accepted. A defect found there is recorded and fixed in its turn. It doesn't decide whether a stage's ordinary behaviour is accepted |
| A node that never returns | Hardware lost, an owner who stops | A fault the others must survive: what it held, signed and was owed is each stage's to handle (vouchers running to their expiry, a withdrawal, a quorum counted without it) |

The validation plans test interruptions of 1 day and of 7 days and restarts in the middle of work, and the node recovers from all of them whole: those are ordinary. A node away for 30 days is prolonged. No number of days divides the two: the maintainer accepted the assumption on 2026-12-20 without one. A scenario says which kind it tests, and why.

**What follows for validation:**

- A simulated world of ordinary behaviour keeps every node online from the time it joins. No node is sent away at random or on a schedule as part of ordinary life. ([ADR 0047](0047-community-subscriptions-and-hosting.md#part-3-worlds-without-routine-outages) decided this for distribution on 2026-12-13, and for the standing run with it.)
- Time offline is introduced on purpose, in a scenario that says so and says which of the three kinds it tests.
- A mark of ordinary behaviour doesn't depend on a node returning from prolonged time offline. Where a plan written before this date has one that does, the plan says so beside it and reads it as a resilience result.
- A result found only because a node was offline for a prolonged time is recorded as a resilience finding. It doesn't steer or hold up ordinary work, unless the design is also wrong for nodes that stay on.

**What it doesn't change.** Results recorded before keep their criteria and their misses. The clauses in marks that count a node's time online stay, for the scenarios that take nodes offline. Stage 7 still measures how a quorum behaves when nodes fail ([Doc 42](../42-p12-build-plan.md)).

**Known today** ([stage 5.6's results](../testing/p12-standing.md#part-8s-two-nodes-back-from-30-days-away)): a node back from 30 days away keeps no community peer and takes no further part. It is a resilience defect, on the list of work to do, and not a condition of stage 5.6. Such findings are kept in [the resilience record](../testing/resilience.md), apart from the stages' results, and don't hold up ordinary development (2026-12-20).
