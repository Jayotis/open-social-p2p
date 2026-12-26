# ADR 0006: Desktop-first, always-on personal node

**Status:** Accepted (2026-10-21); amended 2026-12-20 ([continuous operation is a permanent assumption](#amendment-2026-12-20-continuous-operation-is-a-permanent-assumption)) and 2026-12-26 ([the owner is warned when her node can't be reached](#amendment-2026-12-26-the-owner-is-warned-when-her-node-cant-be-reached)). Supersedes the hosted-node plan in [ADR 0001](0001-home-node-architecture.md) and amends a non-goal in [Vision and principles](../01-vision-and-principles.md).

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

## Amendment (2026-12-26): the owner is warned when her node can't be reached

Set by the maintainer on 2026-12-26: Kim's own node being out of reach is a critical condition, apart from one community that isn't arriving. Until then the app said so on Home, and only while it was open. With the app closed, Android's check in the background caught the error and told nobody.

**What the app does now (Android).** The check that asks the node what's new in Activity, about every 15 minutes while the app isn't on screen, first asks whether the node answers.

| What the check finds | What follows |
| --- | --- |
| No answer: no connection, or none that brought a reply | It counts. The second in a row warns Kim, once: "Can't reach your node. It hasn't answered since 14:05, though this phone has internet. Check that it's switched on and connected." |
| The node answers, whatever it says, an error included | The warning goes, and the count starts anew |
| The node answers that it doesn't know this phone any more | The same: it can be reached. The app has its own words for this one, with *Pair again* |
| The phone has no working internet, before or after asking | Nothing. It neither counts nor takes a warning away |
| A fault of the app's own, such as a key it can't read | The same |

- **When.** About half an hour after the node went, and longer while the phone sleeps, as Android then holds checks back. A node that restarts for an update is back long before the second.
- **The phone's internet** is what Android found out by itself: a network it has seen reach the internet, and lets the app use now. Wi-Fi with nothing behind it isn't one, and a VPN isn't taken at its word. The app sends nothing to find out.
- **It goes by itself** at the next check the node answers, or within 20 seconds with the app open. Nothing says "it's back".
- **Once for each time.** Hours of it say nothing more, also once Kim put the warning away. If she doesn't allow notifications, she's warned at the first check after she does.
- **Apart from everything else.** It has its own notification, and its own channel, "Your node", in Android's settings. No setting of the app's turns it off, neither the Front Page nor any of a community's. Tapping it opens the node's screen, and leaves it up.
- **Nobody else is asked.** Her phone asks her node, as before, and no service watches either.

**What it can't tell.** "Can't reach" isn't "is off". The node's home may have lost its internet, or the relay between the two may be out of order. A VPN on the phone that passes nothing on looks the same too. Android doesn't run the checks of an app she stopped in its settings until she opens it again.

**Tried on two phones** (2026-12-26), with a node of the test's own, switched off at 14:11 with the app closed. Every check ran when Android chose.

| | Pixel 3 XL (Android 12) | Pixel 4 XL (Android 16) |
| --- | --- | --- |
| Warned | 14:39, after 28 minutes, by the second check | 14:47, after 36 minutes, by the second check that ran to its end |
| Checks after that, the node still off | 5: no second warning, nothing changed | 3: the same |
| The node on again at 16:01 | The warning went by itself at the next check, 10 minutes later | The app was opened as a tap on the warning opens it: the warning went within 2 seconds |

- On the Android 16 phone the app's network was cut during a check. Android ended that check itself, and ran it again once the network was back. So what the app does when the internet goes away while it asks is covered by its tests, and was not seen on a phone.
- The tap was imitated with what Android had stored for it. It opens the node's screen, also when the app wasn't running and the node was off.

### On an iPhone

There's no warning on an iPhone: Home says it when the app is opened, as before. Apple lets no app check on a schedule of its own, so Android's way can't be brought over. Two things could be built.

1. **A check when iOS allows one.** Apple's background refresh (`BGAppRefreshTask`) runs an app for about 30 seconds, when iOS sees fit. It needs the `fetch` background mode and a task identifier in `Info.plist`, permission to notify, and an answer to whether the phone's internet works, which Apple's `NWPathMonitor` gives only in part. No server is needed. But iOS decides by how often Kim opens the app: a check can be hours away or never come, and there's none after she swipes the app away, or with Background App Refresh off. A critical warning can't rest on it alone. It would be better than nothing, and would have to be described as such.
2. **A push.** Only Apple's push service reaches a closed app dependably. A node that's off can't send one, so something else has to notice its silence: a service that watches nodes, or another person's node. And Apple takes pushes for an app only from whoever holds its developer's key, so the project would have to run the sender in either case. That is an outside service that learns when people's nodes are up, which the maintainer ruled out for this work. It would need a decision of its own.
