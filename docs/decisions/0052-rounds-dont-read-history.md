# ADR 0052: A round with nothing new doesn't read a community's history

**Status:** Accepted (2026-12-19). The maintainer set the principle: idle synchronization should not repeatedly scan a community's entire retained history. The wording of the rule, what it allows, and how it's enforced are written out below from that, and each is the maintainer's to confirm or change ([what was added](#what-this-record-adds-to-the-maintainers-words)).

## Context

A node subscribed to a community runs a round every 3 minutes: it asks a few peers what they have, takes in what's new, keeps within its owner's storage budget, walks new vouchers, and fetches files. In a settled community most rounds find nothing new. They are **idle rounds**, and a node spends nearly all its life in them. The usual node is a small always-on computer, so what an idle round costs is what OSP costs its owner.

Stage 5.6's size trial ran two communities of 20 nodes for 120 test days ([the trial](../testing/p12-standing.md#the-size-trial-part-1-seed-501-2026-12-19)). The CPU time of a node's round grew from 50 ms in the first ten days to 143 ms in the last ten. The records a node took in each day stayed about the same. What grew was what it already held: from about 150 records to about 1,700.

A profile of one more day, run from the trial's final databases, shows where the time went. It samples which function each thread is running, 199 times a second of CPU time.

| What the round was doing | Share of all CPU time |
| --- | --- |
| Working out the storage budget, which a round does at least four times | 52% |
| of that: adding up the bytes of every record the community holds, twice over | 36% |
| of that: looking for records to trim from communities the owner has left (there were none; the query read every record to find that out) | 12% |
| of that: listing the files the node would still fetch | 7% |
| A walk batch reading and parsing every voucher held before looking for one to walk (nearly always there was none) | 24% |
| SQLite parsing the text of statements it had parsed before | 5% |
| Answering peers | 3% |

Three quarters of the CPU time went to reading history that hadn't changed since the last round, to arrive at the same numbers as the last round. The same pattern, at 1,000 members, stopped a newcomer from ever catching up: serving one voucher read the whole table of walked vouchers ([the defect](../testing/p12-standing.md#the-voucher-serve-defect-found-by-part-11-and-fixed)).

None of these was a wrong answer. Each was a correct query whose cost nobody had measured at size.

## Decision

**The work a node does in a round is bounded by what changed since its last round, plus a fixed amount. It is never in proportion to the records, vouchers or files the community has accumulated.**

In practice:

1. **An idle round reads no table through.** It may look rows up by key or through an index, which costs a little more as a table grows (a deeper tree: a step or two per tenfold). It may read a bounded batch. It may not visit every record, voucher, dependency or held file of a community, or of the node, to decide that nothing needs doing.
2. **A round with something new does work in proportion to what's new.** Taking in 5 records may cost 5 records' worth of checking and what they wake. It may not cost a pass over the other 50,000.
3. **A total the round needs is kept, not recomputed.** Where a round needs a sum over history (the bytes a community's records take), the database keeps that sum as the rows change, in the same transaction as the change, so there is no moment when the two disagree. The same goes for a set a round acts on: the vouchers old enough to let go are found by what happened since the last look (a date passed, a record that named one went), not by going through every old voucher again.
4. **A kept total is not a cached decision.** Nothing here lets a node remember a decision (who is a member, what fits the budget, what to fetch) and reuse it after its inputs may have changed. Decisions are made from current data every time. What changes is only how the data is read: a sum that the database maintains, in place of adding the rows up again.
5. **Work over a whole history is allowed where it is the job:** a newcomer's first catch-up, a node starting up or migrating its database, a change of the owner's budget, an explicit repair or audit. These happen once or on request, not every 3 minutes. Each should still be bounded in batches so that it can't hold up a round.

The same holds for answering a peer: what a request costs the node serving it depends on what was asked for, not on how much the server holds.

## How it's enforced

A principle that isn't tested lasts until the next query written in a hurry. So:

- **Scale tests in CI** (tier 2 of [the testing tiers](../testing/README.md)). A node is given a small history and a large one, runs the same idle round on each, and the test counts what every database statement cost in steps of SQLite's engine. That count is the same on every machine for the same rows, so it can be held to a bound, which a time can't. The test fails if any statement's cost grew with the history, and it names the statement.
- **Every kept total is checked against the plain sum.** In test builds, each read of a kept total also adds the rows up the slow way and compares, and each sweep found by what changed is followed by the old read of everything, which must find nothing left. So every test that exercises the node also checks these, whatever it was written to test. A database that is opened checks its totals once against its rows and writes them again from the rows if they differ.
- **A statement written a new way is held to the old one.** Where a query was rewritten to read less, a test runs both on rows made at random and compares every row.
- **Changes are measured before and after** on databases aged by a real run, with [`osp-standing bench`](../testing/README.md#measuring-a-change-to-the-node). The results go in the testing records.
- **Review:** a new statement on a round's path, or on a request's, says in its comment what bounds it.

## What this doesn't decide

- **How large a history a node keeps.** Retention is ADR 0047's and ADR 0048's. This is about what it costs to keep it, not how much is kept.
- **The cost of a walk batch that does have vouchers to walk.** Today it loads every voucher the community holds, which is in proportion to history and so against rule 2. It changes membership decisions if done wrong, so it is fixed apart, with a test that the verdicts are the same, voucher for voucher, as the present walk gives.
- **Disk space and writes.** A database several times the size of the records in it, and how often a node writes to flash storage, are scaling concerns of their own ([recorded with the trial](../testing/p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha)).

## Consequences

- A node's idle cost stays about flat as its communities age. An SBC that copes on day 1 copes on day 400.
- Long measured worlds get cheaper by the same amount, since a world's cost is its nodes times its rounds times the cost of a round.
- Writes get a little dearer: each record stored or removed also updates a total. That is paid once a record, not once a round.
- The schema carries more triggers, and a migration that adds a kept total has to fill it from the rows that exist. Each is tested against the plain sum.

## What this record adds to the maintainer's words

The maintainer's instruction was the principle in one sentence, with two conditions on the work that follows it: the changes must be shown equivalent in protocol behaviour, membership decisions and storage accounting, and must not introduce stale cached decisions. Written here beyond that, for confirmation:

- Extending the rule from idle rounds to rounds with something new (rule 2) and to answering peers.
- The line between a kept total and a cached decision (rules 3 and 4).
- The list of what may still read a whole history (rule 5).
- Counting engine steps as the enforced measure, and checking kept totals against the plain sum in every test build.
