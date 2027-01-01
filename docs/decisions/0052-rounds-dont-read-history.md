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

6. **A statement's plan is made once, from its text.** The statements a round runs over and over are kept prepared, and the database is set to plan a statement from its text alone, never from the values bound to it. Left as it comes, SQLite reads a bound `LIMIT` while planning and plans the statement again every time a value is bound: work in proportion to nothing, on every statement of every round. (Added on 2026-12-19 from the measurements below: once the statements were cheap to run, planning them again was most of what was left.) What it gives up: SQLite can no longer use a bound value to pick an index that covers only some rows (one made with a condition), or to search an index for a bound `LIKE` pattern. The node's six such indexes are each reached by a constant written in the statement, and no statement binds a `LIKE` pattern (both checked on that date). A new statement that needs such an index writes the constant in its text.

The same holds for answering a peer: what a request costs the node serving it depends on what was asked for, not on how much the server holds.

## How it's enforced

A principle that isn't tested lasts until the next query written in a hurry. So:

- **Scale tests in CI** (tier 2 of [the testing tiers](../testing/README.md)). A node is given a small history and a large one, runs the same idle round on each, and the test counts what every database statement cost in steps of SQLite's engine. That count is the same on every machine for the same rows, so it can be held to a bound, which a time can't. The test fails if any statement's cost grew with the history, and it names the statement. It also fails if any statement was planned again while it ran.
- **Every kept total is checked against the plain sum.** In test builds, each read of a kept total also adds the rows up the slow way and compares, and each sweep found by what changed is followed by the old read of everything, which must find nothing left. So every test that exercises the node also checks these, whatever it was written to test. A database that is opened checks its totals once against its rows and writes them again from the rows if they differ.
- **A statement written a new way is held to the old one.** Where a query was rewritten to read less, a test runs both on rows made at random and compares every row.
- **Changes are measured before and after** on databases aged by a real run, with [`osp-standing bench`](../testing/README.md#measuring-a-change-to-the-node). The results go in the testing records.
- **Review:** a new statement on a round's path, or on a request's, says in its comment what bounds it.

## As built and measured (2026-12-19)

Measured on the size trial's world at 120 days, carried on for one more day, before and after ([the record, with how it was measured and what was checked](../testing/p12-standing.md#idle-rounds-before-and-after-2026-12-19)):

| A node's round | Before | After |
| --- | --- | --- |
| CPU time | 141 ms | 21 ms |
| Steps of the database engine | 711,252 | 42,287 |
| From a world's first days to its 120th | 52 → 143 ms | 18 → 21 ms |

What was built:

- **Kept totals** (rule 3): the bytes of each community's records, in all and for each part the budget treats apart (essential, waiting, deleted), in `community_record_totals`, kept by triggers on the tables they are sums of. Checked against the plain sums when a database opens, and in test builds when it closes.
- **Sets found by what changed** (rule 3): old vouchers to let go are swept by date from where the last sweep stopped, and a voucher is looked at again when a record that named it goes (a queue the triggers fill).
- **Queries that start from what is new** (rules 1 and 2): files to fetch, files to recover and authors to ask start from the records of the last 48 hours; former subscriptions start from the list of them; forgetting settled voucher rows goes by an index on their date.
- **Statements kept prepared, plans from their text** (rule 6).
- **The scale test** (`crates/osp-sim/tests/scale_rounds.rs`): 20 members' generated history of 60 days against one of 240, a second node caught up from the first, 10 idle rounds counted at each once both are settled. At the node that holds the history: 5,012 steps a round on the short one, 5,019 on the long one. At the one that caught up: 5,140 and 5,170. Its list of statements allowed to grow is empty.

### The week's files, found from the files (2026-12-29)

**What was against the rule, and wasn't seen by the scale test.** The statements that ask which new posts' files a node lacks started "from the records of the last 48 hours" (above), a week since stage 4.6. That was in proportion to what's new while a community's records were posts. Stage 6 made replies and reactions community records, so the statements visited each of a week's replies to find the week's few files, five times a round. Stage 6.5's exploratory round measured it: 40,000 engine steps each time run on a node holding 2,400 replies of the last week, 235,000 after a flood, and nine tenths of a round ([the report, finding 3](../testing/p12-threads.md#the-two-statements-corrected-and-measured-again-2026-12-29)). The scale test's history has no replies, so it didn't show.

**Corrected,** on the maintainer's authorization after the external review: a file's row carries its record's date and an index on it, and the three statements start from the week's files. What they select, the order, the authors' turns, the retries, the limit and every protection of this record are as they were; rule 4 holds, since the date is the record's own and no decision is kept.

| On copies of homes the exploratory round left | Before | After |
| --- | --- | --- |
| A round alone, busy community at 45 days | 75.3 ms | 6.4 ms |
| The same, a flooded node | 298.9 ms | 7.3 ms |
| Engine steps of each statement, each time run | 40,000, and 235,000 flooded | 1,350, and 1,500 flooded |

**Held by tests:** the three statements give the same rows in the same order read three ways, on rows made at random; they take the same steps beside 200 replies of the week and beside 20,000; and the migration tests hold each file's date to its record's on the databases from before. A test build checks the same as each database closes.

### A list asked for from a date (2026-12-30)

**What was against the rule:** a node asks for a peer's discussion from a date on. That's its horizon when it reads the list for the first time, and since ADR 0049's amendment of 2026-12-29 a reopening's date. The peer read its list from the first record and left out what was older, at 45 engine steps a reply. A founder's node keeps all of a community's talk, so there it had no bound.

**Corrected:** a list asked for from its start begins at the first record dated after the date, or at a delete of one. The peer looks for that place from both sides in turn, each time four times as far: among all that's dated after the date, by the index on dates there already was, and from the list's start on. So finding it costs a few times the cheaper of the two. The list is made by the same query as before, and a request from further on in a list is as it was.

| Replies before the date | Dated after it | Listed | Steps, read from the list's start | Steps now |
| --- | --- | --- | --- | --- |
| 200 | 5 | 5 | 9,358 | 531 |
| 20,000 | 5 | 5 | 900,358 | 531 |
| 100 | 20,000 | 1,000 | 55,602 | 69,032 |
| 1,000 | 20,000 | 1,000 | 96,102 | 135,295 |
| 20,000 | 20,000 | 1,000 | 951,102 | 1,025,377 |

The first two are what a reopening asks for. The others are a newcomer's first page, asked for once a peer. Listing its thousand records takes about 51,000 steps by itself, and finding where they begin adds to that. With 20,000 on both sides the search is most of it: 10 ms in a development build. The first version of the change used the index alone, and there a first page took 99,145 steps with 2,000 to list and 531,145 with 20,000.

**Held by tests:** the list has the same records in the same order as one read whole, on rows made at random. It takes the same steps behind 200 older replies and behind 20,000, and for a first page with 2,000 to list and with 20,000.

### What each newcomer holds, kept as it changes (2026-12-31)

**What was against the rule.** Among newcomers, whoever holds the most of a community's talk on a node gives first when another's reply wants room there (ADR 0049, 6.0d). To find them the node added up all newcomers' replies, and read all the community's to do it, members' too: once for each reply that came and took somebody's place, and once more for a list each time something had changed. That grows with what's held, and it's paid for each record and not each round. The formal round of stage 6.5 [stopped on it](../testing/p12-threads.md#the-round-on-build-2c2770d-stopped-on-its-first-world-2026-12-31): 5,000 reactions took full nodes up to 205 seconds in one round.

**Corrected:** a row for each newcomer in each community says how many bytes they hold, stored and waiting, how many of their records wait, and how many of their replies may go, which are those with no reply under them. Triggers keep it, on the tables it's a sum of (rule 3). An index has those with something to give in the order they give. So the first row says who gives, and somebody who holds a great deal and has nothing that may go isn't looked at.

- **It's added up where it's asked for, once.** The first time somebody is asked for room in a community after a node has started, the rows are made in one pass over that community's replies. That's what each such reply cost before. From then on the triggers keep them. On a node where newcomers never fill what they're sure of, nothing is added up and nothing is kept.
- **A reply that's refused doesn't undo it.** What's done for a reply that finds no room is undone with it, and the pass would be too, to be made again for the next. So it's made ahead of a reply's own transaction, once newcomers hold over half of what they're sure of.
- **It's in memory, and never on disk.** The rows are in a database of the connection's own. So there is no migration, nothing goes stale in a file, and an older database is used as it is. They aren't in a temporary table: SQLite moves those to files once they grow. A node with no space for such files couldn't go on, each reply that goes would be a write to its disk, and the order among equals, which rests on the node's secret (ADR 0049), could be read there.
- **It's undone with what changed it.** The triggers run in the same transaction, so a reply that finds no room after all leaves the row as it was.
- **It's written for each newcomer's reply that's stored or goes,** and for a reply under a newcomer's.

| A newcomer's reply comes to a node whose room is gone, and somebody gives for it | Steps, before | Now |
| --- | ---: | ---: |
| 1,000 newcomers' replies held, by 100 people | 19,456 | 2,860 |
| 14,000, by 1,400 | 232,664 | 2,867 |
| The same, beside 200,000 of members' | 1,432,253 | 2,878 |
| 100,000, by 10,000 | 1,642,654 | 2,879 |
| 100,000, by 10,000, of whom the 3,000 who hold the most have nothing that may go | 2,392,186 | 2,896 |
| The same reply where there's room, at every size | 940 | 1,080 |
| And on an ordinary node, where nothing is kept | 940 | 987 |

**One decision is another now, and was wrong before.** Replies that are stored together, as the path above an answer is (ADR 0049, 6.0d), read what newcomers hold once, and followed it by hand from one reply to the next. After an answer that a member had taken back, what was followed no longer matched the rows: her answer was counted with what she holds as a newcomer, or what came back from the members' part was missed. For the rest of that path somebody could give who held less than another. Nothing is followed by hand any more, and whoever holds the most gives, as the rule says.

**What it costs instead, and what still grows:**

- **The first question in a community after a start** reads all its replies once, members' too (rule 5). With 14,000 newcomers' replies it takes 22 ms, and 0.7 s with 200,000 of members' beside them. Read from the test machine's disk, as when a machine has just started, it's 0.2 and 1.1 s, and more on a slower one. Before, each newcomer's reply that gave way read the same.
- **Memory,** from that question on: some 360 bytes for each newcomer who has something in that community here. That's half a megabyte for 1,400 of them and 18 for 50,000. What newcomers' talk may take of the node's room bounds it: a reply with its author's declaration counts for 1,342 bytes at least, so this is at most a little over a quarter of that. Before, each pass made a list of them all in memory and let it go again.
- **Each newcomer's horizon** (since 2026-12-31, [ADR 0049](0049-community-threads-and-replies.md#amendment-each-newcomer-has-a-horizon-2026-12-31)): the newest reply of theirs that went for room, and the most room there was since, are in the same database in memory. That's for 4,096 newcomers of a community at most, with some 590 notes of its room, and the traces of what went in the last ten minutes, in a table that has a fixed size: 1.3 MB for all of it at most. The traces of what went before its own date are on disk too, 0.4 MB at most and as a rule nothing. A reply that goes writes a row, and its trace if it's dated that late. A record of discussion that comes writes a note if there's more room than was noted, and each newcomer's reply looks up its author's. A reply that others go for takes 3,191 to 3,271 steps with it, where the table above has 2,860 to 2,896. Where a flood's go that were said just now it's some 70 more, and 160 where they're dated ahead of the node's clock. One where there's room takes 1,103 at most, and 1,010 on an ordinary node. An entry that's asked about before a fetch takes 176, where it took 140. All of them are the same whatever is held and however many went.
- **One author's own replies.** Which of them is the oldest that may go is read from the oldest day on. A node takes ten newcomer's replies a day of one identity, so the days a node keeps bound it.
- **Declarations, once for a batch of replies.** Before a node fetches the first reply of somebody of whom it holds none, it looks for a declaration of theirs that was left here without a reply, among all of the community's. That is read once each time something changed, and so once for up to a hundred replies: 14 steps for each newcomer, 2 ms with 1,400 of them and 77 ms with 50,000. It was so before.
- **Entries for what went, once a node keeps as many as it may** (ADR 0049, 6.0h). Each reply that goes is one more, and then a thread's go. Which thread's is looked for among all that have some: beside 6,000 replies in 100 threads a reply that comes takes 8,846 steps, and 62,383 where they're in 1,000. It was so before, on top of the pass: 106,803 and 160,348.

**Held by tests:** the way it was worked out before is kept for the tests alone, adding up afresh each time. Both decide on the same rows in every store test in which a reply gives way, and on histories drawn at random: the same records, in the same order, for the same room. A reply that others go for takes the same steps beside 300 replies and 3,000, held by 30 people or by 1,000, and beside 3,000 of members'. What newcomers hold is added up once after a start, and not for each reply that finds no room. And a test build checks the rows against the plain sums each time a database closes.

Still against the rule, each to be fixed with its own test and measurement:

| What | Grows with | Why it is left for now |
| --- | --- | --- |
| A walk batch that has a voucher to walk loads every voucher the community holds | Vouchers held | Changing it wrongly changes who is a member. It needs a test that every verdict stays the same, voucher for voucher |
| A waiting voucher has a row for every missing voucher its proof reaches, however far back | Depth of the proof times vouchers waiting | 5.0 million rows at a newcomer to 1,000 members before the vouchers could be fetched (#572). With them fetched, how large it gets on the way isn't measured |
| The bytes of files held are added up four times a round | Files held, so the owner's budget, not the community's age | Over a third of the steps left. The same kept total as for records would do it |
| A peer's list of IDs goes again over records it can't serve after the asker's place in the list | Records held and not servable | Seen only at a newcomer that was stuck (#572). Not measured since |
| A newcomer's fill queries read all the community's files | Files in the community | Only during its first 48 online hours, which rule 5 allows; they should still be in batches |
| For a member's reply that takes an older one's place, the one that goes is looked for by date among all replies, the newcomers' too | Newcomers' replies held: 35 steps for each, so 2.1 million beside 60,000 | Seen while what newcomers hold was measured (2026-12-31), and the same before it was kept. A member's reply on a full node pays it, and a flood's don't. It needs an index by part and date |
| When a peer's list of a thread the owner opened was read to its end on a full node, room to remember that is looked for outside the thread, one person after the other | The same: 35 steps for each reply in the thread | As above. It's once for each such list, and only of a thread she opened |
| 35 commits a round with nothing new, 15 of them each pull recording its place in a peer's list | Rounds, not history | Not this rule's subject, but the same waste: writes to flash for no change ([scaling concerns](../testing/p12-standing.md#scaling-concerns-outstanding-before-the-public-alpha)) |

## What this doesn't decide

- **How large a history a node keeps.** Retention is ADR 0047's and ADR 0048's. This is about what it costs to keep it, not how much is kept.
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
- Rule 6, on plans, which the measurements added.
