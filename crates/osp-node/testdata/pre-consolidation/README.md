# Databases from before the cleanup

Two nodes' databases as the code wrote them before stage 4's cleanup began, for the upgrade test in `src/db/migration_tests.rs`: a build after the cleanup must open them and find all they held.

| File | What it is |
| --- | --- |
| `alice.db` | The database of Alice's node, the author's and the issuer's: Gardeners founded and subscribed to, her own post's file held as her own, three days of Kim's work credited, and the voucher her node signed for Kim. |
| `kim.db` | The database of Kim's node, a subscriber's: its subscription, Gardeners' records, and the file held for the community and counted against its share. |
| `facts.json` | What each node told of itself before it stopped: the community, the file, the work, the vouchers, each identity's standing row. The test looks for these again. |

**How they were made.** By `tests/make_upgrade_fixture.rs` on the branch `fixture/pre-consolidation-tag` (commit 8a7bf16), which adds only that test and its workflow to the code tagged `archive/pre-consolidation` (main at 7275c28, 88 migrations), run by that branch's own workflow on GitHub. Each `.db` is a whole copy of the node's database (SQLite's `VACUUM INTO`) taken after the node stopped, and is kept as it was written. Every identity in them was made for the test and is used nowhere else. They're SQLite files and not SQL text because the secret scan takes the public keys in signed records for secrets.

**Made twice.** First on 2026-12-16 from main at 834b74b (commit 26f747a on the branch `fixture/pre-consolidation-db`), then again on 2026-12-18 from the tagged code, since the node's code had changed between the two. These are the second. The schema is the same in both, table for table. One difference in what they hold: when Alice's node stopped this time, one identity's standing hadn't been worked out yet, so her database has two standing rows and one identity marked for working out, where the first had three rows.

**They aren't made again.** After the cleanup the code no longer writes a database like these, which is the point.
