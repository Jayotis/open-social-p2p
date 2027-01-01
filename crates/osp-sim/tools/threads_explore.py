#!/usr/bin/env python3
"""What a world of threads' files say beyond the judge's report.

Reads the directory `osp-threads a`, `copy` or `c` wrote and prints tables
in Markdown. Asked for by the maintainer for stage 6.5's exploratory round
(2026-12-28), from the records a run already keeps:

1. replies and reactions by the age of the subscriber, each community;
2. how long a node is on no other node's list, and delivery as it's listed;
3. what is read from actual pulls and what from the hourly lines of lists;
4. a community's budget as used, beside the disk its node takes, the first
   storage pressure, and what went for files;
5. how long a node waited for a tenth of its room, and what it lacked;
6. asks for records the harness's register doesn't hold;
7. what a node's round costs as the days go by;
8. the replies a node's log leaves waiting, looked up in its database;
9. the posts the judge says stopped being shown, with their receipts;
10. who holds the files of placed posts at the run's end.

Nothing here is a mark: `osp-threads report` judges. Two sources are kept
apart throughout. "Pulls" is a node's own event log: what it asked a peer
for, what came, from whom and when. "Hourly lines" is a line an hour of
who each node lists and what it holds: anything read from them is true at
the hour's end and inferred for the minutes between.

Usage: threads_explore.py DIR [--kept-from DIR_OF_THE_WORLD_COPIED]
"""

import collections
import glob
import json
import os
import statistics
import sys

HOUR = 3600 * 1000
DAY = 24 * HOUR
ROUND = 3 * 60 * 1000
SMALL_RECORD = 1024
AGES = [
    ("under 6 hours", 0, 6 * HOUR),
    ("6 to 24 hours", 6 * HOUR, DAY),
    ("1 to 3 days", DAY, 3 * DAY),
    ("3 to 7 days", 3 * DAY, 7 * DAY),
    ("over 7 days", 7 * DAY, 1 << 62),
]
WINDOWS = [("1 h", HOUR), ("6 h", 6 * HOUR), ("24 h", DAY)]


def lines(path):
    if not os.path.exists(path):
        return
    with open(path) as f:
        for line in f:
            if line.strip():
                yield json.loads(line)


def pct(part, whole):
    return "–" if whole == 0 else f"{100.0 * part / whole:.1f}%"


def mid(values):
    return "–" if not values else f"{statistics.median(values):.1f}"


def most(values):
    return "–" if not values else f"{max(values):.1f}"


def age_of(ms):
    for name, low, high in AGES:
        if low <= ms < high:
            return name
    return AGES[0][0]


def table(head, rows):
    print("| " + " | ".join(head) + " |")
    print("|" + "|".join("---" if i == 0 else "---:" for i in range(len(head))) + "|")
    for row in rows:
        print("| " + " | ".join(str(c) for c in row) + " |")
    print()


class Run:
    def __init__(self, d):
        self.d = d
        meta = json.load(open(os.path.join(d, "meta.json")))
        self.t0 = meta["t0_ms"]
        self.nodes = json.load(open(os.path.join(d, "nodes.json")))
        self.by_name = {n["name"]: n for n in self.nodes}
        self.by_identity = {n["identity"]: n for n in self.nodes}
        self.by_endpoint = {}
        for n in self.nodes:
            for e in [n["media"]] + n.get("endpoints", []):
                self.by_endpoint[e] = n["name"]
        self.subscribers = [n for n in self.nodes if n["role"] != "visitor"]
        self.communities = sorted({n["community"] for n in self.subscribers})
        # The harness's own log.
        self.words = {}
        self.taken_back = set()
        self.left = {}
        self.away = collections.defaultdict(list)
        self.room_set = {}
        self.first_ms, self.end_ms = None, self.t0
        for line in lines(os.path.join(d, "harness.jsonl")):
            kind, v = next(iter(line.items()))
            at = v.get("at_ms") if isinstance(v, dict) else None
            if at:
                self.end_ms = max(self.end_ms, at)
                self.first_ms = at if self.first_ms is None else min(self.first_ms, at)
            if kind == "replied":
                self.words[v["reply"]] = v["words"]
            elif kind == "took_back":
                self.taken_back.add(v["reply"])
            elif kind == "left":
                self.left[v["node"]] = at
            elif kind == "away":
                self.away[v["node"]].append((at, v["back"]))
            elif kind == "room":
                self.room_set[v["node"]] = (at, v["bytes"])
        # A copy goes on from another world's day: its own days start there.
        self.from_ms = self.first_ms if self.first_ms is not None else self.t0
        self.records = {}
        for r in lines(os.path.join(d, "records.jsonl")):
            self.records[r["id"]] = r
        self.community_id = {}
        for line in lines(os.path.join(d, "harness.jsonl")):
            if "founded" in line:
                self.community_id[line["founded"]["id"]] = line["founded"]["community"]
        self.arrived = collections.defaultdict(dict)  # node -> id -> (at, peer)
        self.asked_unknown = collections.defaultdict(list)
        self.came_any = collections.defaultdict(set)
        self.came_kind = {}
        self.first_served = {}  # node name -> first time a record was fetched from it
        self.pulled_by = collections.defaultdict(set)  # node name -> who fetched from it
        self.fetches = collections.Counter()  # (asker, peer name) -> records stored
        self.gone = collections.defaultdict(list)
        # (community, day) -> rounds, their wall time, their pulls', their
        # worker questions', the walks', the longest round, all in ms.
        self.round_cost = collections.defaultdict(lambda: [0, 0.0, 0.0, 0.0, 0.0, 0.0])
        self.hours = {}
        self.days = {}
        for n in self.nodes:
            self._node(n["name"])

    def dir_of(self, name):
        return os.path.join(self.d, "nodes", name.lower())

    def _node(self, name):
        community = self.by_name[name]["community"]
        visitor = self.by_name[name]["role"] == "visitor"
        for line in lines(os.path.join(self.dir_of(name), "events.jsonl")):
            e = line["event"]
            if not isinstance(e, dict):
                continue
            if "Round" in e and not visitor:
                r = e["Round"]
                cost = self.round_cost[(community, (r["began_ms"] - self.t0) // DAY)]
                cost[0] += 1
                cost[1] += r["took_us"] / 1000
                cost[2] += sum(p["took_us"] for p in r["pulls"]) / 1000
                cost[3] += r["workers_us"] / 1000
                cost[5] = max(cost[5], r["took_us"] / 1000)
            elif "Walked" in e and not visitor:
                w = e["Walked"]
                self.round_cost[(community, (w["at_ms"] - self.t0) // DAY)][4] += w["took_ms"]
            elif "Came" in e:
                c = e["Came"]
                how = c["came_as"] if isinstance(c["came_as"], str) else next(iter(c["came_as"]))
                self.came_any[c["id"]].add(name)
                self.came_kind[c["id"]] = c.get("kind")
                peer = self.by_endpoint.get(c.get("peer"))
                if how == "Stored":
                    self.arrived[name].setdefault(c["id"], (c["at_ms"], peer))
                    if peer:
                        self.fetches[(name, peer)] += 1
                        self.pulled_by[peer].add(name)
                        if peer not in self.first_served or c["at_ms"] < self.first_served[peer]:
                            self.first_served[peer] = c["at_ms"]
            elif "Woke" in e:
                w = e["Woke"]
                how = w["came_as"] if isinstance(w["came_as"], str) else next(iter(w["came_as"]))
                if how == "Stored":
                    peer = self.by_endpoint.get(w.get("from"))
                    self.arrived[name].setdefault(w["id"], (w["at_ms"], peer))
            elif "Asked" in e:
                a = e["Asked"]
                for i in a["ids"]:
                    if i not in self.records and i not in self.community_id:
                        self.asked_unknown[i].append((name, a["at_ms"], self.by_endpoint.get(a["peer"])))
        for g in lines(os.path.join(self.dir_of(name), "gone.jsonl")):
            self.gone[name].append(g)
        self.hours[name] = list(lines(os.path.join(self.dir_of(name), "hours.jsonl")))
        self.days[name] = [l for l in lines(os.path.join(self.dir_of(name), "days.jsonl")) if not l.get("start")]

    def when(self, ms):
        day, rest = divmod(ms - self.t0, DAY)
        return f"day {day}, {rest // HOUR:02d}:{rest % HOUR // 60000:02d}"

    def there(self, node, at):
        """Whether a subscriber's node was subscribed at `at`."""
        if node["joined_ms"] > at:
            return False
        left = self.left.get(node["name"])
        return left is None or left > at


def replies(run):
    """Replies in words and reactions of this run's own days, not taken back."""
    for r in run.records.values():
        if r["kind"] != "reply" or r["id"] in run.taken_back:
            continue
        if r["published_ms"] < run.from_ms:
            continue
        author = run.by_identity.get(r["author"])
        if author is None or author["role"] == "visitor":
            continue
        yield r, author, run.words.get(r["id"], r.get("founding", True))


def delays(run, r, author):
    """For each subscriber there when `r` was signed, the author aside: the
    minutes until her node stored it, or None. From pulls."""
    out = []
    t = r["published_ms"]
    for n in run.subscribers:
        if n["community"] != author["community"] or n["name"] == author["name"]:
            continue
        if not run.there(n, t):
            continue
        got = run.arrived[n["name"]].get(r["id"])
        out.append((n, None if got is None else max(0, got[0] - t)))
    return out


def by_age(run):
    print("## 1. Replies and reactions by the subscriber's age")
    print()
    print(
        "From pulls: when each node's own log says a record was stored. A record is counted for every subscriber "
        "of its community who was there when it was signed, its author aside, whether or not her node had room: "
        "the stricter of the report's two shares. Replies taken back are left out. A window is counted only for "
        "records signed at least that long before the run's end. Age is from the day a node subscribed to the "
        "moment the record was signed; founding members' nodes subscribe as the world starts."
    )
    print()
    for kind, want in (("Replies in words", True), ("Reactions", False)):
        for by, title in (
            ("author", "by the age of the node that wrote it: does a new subscriber's record get round?"),
            ("receiver", "by the age of the node that is to receive it: does a new subscriber get what others write?"),
        ):
            rows = []
            for community in run.communities:
                cells = collections.defaultdict(lambda: collections.defaultdict(lambda: [0, 0]))
                records = collections.defaultdict(lambda: [0, 0, 0, []])
                for r, author, words in replies(run):
                    if words != want or author["community"] != community:
                        continue
                    t = r["published_ms"]
                    ds = delays(run, r, author)
                    if not ds:
                        continue
                    a_age = age_of(t - author["joined_ms"])
                    if by == "author":
                        rec = records[a_age]
                        rec[0] += 1
                        if t + HOUR <= run.end_ms:
                            rec[1] += 1
                            within = sum(1 for _, d in ds if d is not None and d <= HOUR)
                            if within >= 0.95 * len(ds):
                                rec[2] += 1
                        got = sorted(d for _, d in ds if d is not None)
                        half = (len(ds) + 1) // 2
                        if len(got) >= half and half > 0:
                            rec[3].append(got[half - 1] / 60000)
                    for n, d in ds:
                        age = a_age if by == "author" else age_of(t - n["joined_ms"])
                        for w, span in WINDOWS:
                            if t + span <= run.end_ms:
                                cell = cells[age][w]
                                cell[1] += 1
                                if d is not None and d <= span:
                                    cell[0] += 1
                for name, _, _ in AGES:
                    if name not in cells:
                        continue
                    row = [community, name]
                    if by == "author":
                        rec = records[name]
                        row += [rec[0], f"{rec[2]} of {rec[1]}", mid(rec[3])]
                    row.append(cells[name]["1 h"][1])
                    for w, _ in WINDOWS:
                        row.append(pct(*cells[name][w]))
                    rows.append(row)
            if not rows:
                continue
            print(f"**{kind}, {title}**")
            print()
            head = ["Community", "Age"]
            if by == "author":
                head += ["Records", "Reached 95% within the hour", "Minutes to half (median)"]
            head += ["Node-records judged at 1 h", "Held within 1 h", "6 h", "24 h"]
            table(head, rows)


def listers(run):
    """For each subscriber's node, at each hourly line: how many other nodes
    of its community list it. From hourly lines."""
    on = collections.defaultdict(dict)  # name -> hour -> set of listers
    hours = set()
    for n in run.subscribers:
        for line in run.hours[n["name"]]:
            hour = line["at_ms"] // HOUR
            hours.add(hour)
            for c in line["communities"]:
                for p in c.get("peers", []):
                    listed = run.by_endpoint.get(p)
                    if listed and listed != n["name"]:
                        on[listed].setdefault(hour, set()).add(n["name"])
    return on, sorted(hours)


def lists(run):
    print("## 2. Nodes on no other node's list")
    print()
    print(
        "A record leaves its author's node only when another node pulls from it. "
        "**From hourly lines:** which nodes list a node, at each hour's end. "
        "**From pulls:** the first time any node's log says it stored a record that came from this node, "
        "and how many different nodes ever did."
    )
    print()
    on, hours = listers(run)
    if not hours:
        print("No hourly lines.")
        print()
        return on
    rows = []
    overlooked = []
    per_node = {}
    for n in run.subscribers:
        name = n["name"]
        mine = [h for h in hours if run.there(n, h * HOUR) and h * HOUR >= max(n["joined_ms"], run.from_ms)]
        if not mine:
            continue
        counts = [len(on[name].get(h, ())) for h in mine]
        first = next((i for i, c in enumerate(counts) if c > 0), None)
        none = sum(1 for c in counts if c == 0)
        stretch = longest = 0
        stretches = []
        for h, c in zip(mine, counts):
            if c == 0:
                stretch += 1
                longest = max(longest, stretch)
            else:
                if stretch:
                    stretches.append((h - stretch, stretch))
                stretch = 0
        if stretch:
            stretches.append((mine[-1] - stretch + 1, stretch))
        served = run.first_served.get(name)
        per_node[name] = dict(
            hours=len(mine),
            first=first,
            none=none,
            longest=longest,
            last=counts[-1],
            served=None if served is None else max(0, served - max(n["joined_ms"], run.from_ms)) / HOUR,
            pullers=len(run.pulled_by.get(name, ())),
            ever=len(set().union(*on[name].values())) if on[name] else 0,
            mid=statistics.median(counts),
        )
        # Established: there for a week or more, and on no list.
        for start, length in stretches:
            if start * HOUR - n["joined_ms"] >= 7 * DAY:
                overlooked.append((name, n["role"], start, length))
    for community in run.communities:
        for role in ("founder", "writer", "member", "newcomer"):
            group = [
                per_node[n["name"]]
                for n in run.subscribers
                if n["community"] == community and n["role"] == role and n["name"] in per_node
            ]
            if not group:
                continue
            firsts = [g["first"] for g in group if g["first"] is not None]
            serveds = [g["served"] for g in group if g["served"] is not None]
            rows.append(
                [
                    community,
                    role,
                    len(group),
                    mid(firsts),
                    most(firsts),
                    sum(1 for g in group if g["first"] is None),
                    mid(serveds),
                    most(serveds),
                    sum(1 for g in group if g["served"] is None),
                    mid([g["none"] for g in group]),
                    most([g["longest"] for g in group]),
                    mid([g["mid"] for g in group]),
                    mid([g["ever"] for g in group]),
                    mid([g["pullers"] for g in group]),
                ]
            )
    table(
        [
            "Community",
            "Role",
            "Nodes",
            "Hours to its first list: median (hourly lines)",
            "Most",
            "Never listed",
            "Hours to the first record fetched from it: median (pulls)",
            "Most",
            "Never fetched from",
            "Hours on no list: median",
            "Longest stretch on none, hours: most",
            "Lists it is on: median hour",
            "Nodes that ever listed it: median",
            "Nodes that ever fetched from it: median (pulls)",
        ],
        rows,
    )
    total = sum(p["hours"] for p in per_node.values())
    none = sum(p["none"] for p in per_node.values())
    print(
        f"Over the run: {none} of {total} node-hours on no list ({pct(none, total)}). "
        f"Nodes on no list at the last hour: {sum(1 for p in per_node.values() if p['last'] == 0)}; "
        f"on 1 or 2: {sum(1 for p in per_node.values() if 0 < p['last'] <= 2)}."
    )
    print()
    longest = sorted(per_node.items(), key=lambda kv: -kv[1]["longest"])[:8]
    print("The nodes longest on no list:")
    print()
    table(
        ["Node", "Role", "Joined", "Longest stretch on none, hours", "Hours on none in all", "Hours to the first record fetched from it (pulls)", "Lists at the last hour"],
        [
            [
                name,
                run.by_name[name]["role"],
                run.when(run.by_name[name]["joined_ms"]),
                p["longest"],
                p["none"],
                "never" if p["served"] is None else f"{p['served']:.1f}",
                p["last"],
            ]
            for name, p in longest
            if p["longest"] > 0
        ],
    )
    if overlooked:
        print(f"**Established nodes overlooked:** {len(overlooked)} stretches on no list by nodes that had been there a week or more:")
        print()
        by_node = collections.defaultdict(list)
        for name, role, start, length in overlooked:
            by_node[(name, role)].append((start, length))
        table(
            ["Node", "Role", "Stretches", "Hours in all", "Longest, hours", "First at"],
            [
                [name, role, len(s), sum(l for _, l in s), max(l for _, l in s), run.when(min(h for h, _ in s) * HOUR)]
                for (name, role), s in sorted(by_node.items(), key=lambda kv: -sum(l for _, l in kv[1]))[:20]
            ],
        )
    else:
        print("**Established nodes overlooked:** none. No node that had been there a week or more was on no list at an hour's end.")
        print()

    # Delivery by how many list the author when the record is signed.
    print("**Delivery by how many nodes list the author's node** at the hour's end before the record was signed (the lists from hourly lines, the arrivals from pulls):")
    print()
    rows = []
    groups = (("on no list", 0, 0), ("on 1 or 2", 1, 2), ("on 3 to 5", 3, 5), ("on more than 5", 6, 1 << 30))
    for community in run.communities:
        cells = collections.defaultdict(lambda: collections.defaultdict(lambda: [0, 0]))
        count = collections.Counter()
        halves = collections.defaultdict(list)
        for r, author, _ in replies(run):
            if author["community"] != community:
                continue
            t = r["published_ms"]
            listed = len(on[author["name"]].get(t // HOUR - 1, ())) if (t // HOUR - 1) in hours else None
            if listed is None:
                listed = len(on[author["name"]].get(t // HOUR, ()))
            group = next(g for g, low, high in groups if low <= listed <= high)
            ds = delays(run, r, author)
            if not ds:
                continue
            count[group] += 1
            got = sorted(d for _, d in ds if d is not None)
            half = (len(ds) + 1) // 2
            if len(got) >= half:
                halves[group].append(got[half - 1] / 60000)
            for _, d in ds:
                for w, span in WINDOWS:
                    if t + span <= run.end_ms:
                        cell = cells[group][w]
                        cell[1] += 1
                        if d is not None and d <= span:
                            cell[0] += 1
        for group, _, _ in groups:
            if count[group]:
                rows.append([community, group, count[group], mid(halves[group])] + [pct(*cells[group][w]) for w, _ in WINDOWS])
    table(["Community", "Author's node", "Records", "Minutes to half (median)", "Held within 1 h", "6 h", "24 h"], rows)

    # As a node becomes listed: its records before and after.
    print("**As a node becomes listed.** For the nodes that were on no list at some hour after they had written something: their records signed while on none, and those signed once listed.")
    print()
    rows = []
    for community in run.communities:
        before, after = [0, 0, []], [0, 0, []]
        nodes = set()
        for r, author, _ in replies(run):
            if author["community"] != community:
                continue
            p = per_node.get(author["name"])
            if not p or p["none"] == 0:
                continue
            t = r["published_ms"]
            listed = len(on[author["name"]].get(t // HOUR - 1, on[author["name"]].get(t // HOUR, ())))
            ds = delays(run, r, author)
            if not ds or t + HOUR > run.end_ms:
                continue
            nodes.add(author["name"])
            into = before if listed == 0 else after
            into[1] += len(ds)
            into[0] += sum(1 for _, d in ds if d is not None and d <= HOUR)
            into[2].append(1)
        rows.append([community, len(nodes), len(before[2]), pct(before[0], before[1]), len(after[2]), pct(after[0], after[1])])
    table(["Community", "Such nodes", "Records signed while on no list", "Held within 1 h", "Records signed once listed", "Held within 1 h"], rows)
    return on


def pulls_and_lines(run, on):
    print("## 3. What is read from pulls, and what from hourly lines")
    print()
    table(
        ["Figure", "Read from"],
        [
            ["When a record reached a node, and from which node", "Pulls: the node's own log of what it asked for and what came"],
            ["A record offered and not taken, and why", "Pulls, and the node's rows of what left it"],
            ["Which nodes list a node; how long it is on no list", "Hourly lines: true at each hour's end, inferred between"],
            ["Why a node lacked a record an hour after it was signed (the report's \"peer retention\")", "Inferred: the hourly lines of who it listed, set against what those nodes held"],
            ["A list read from a peer that had nothing new", "Not logged for each peer: a round's log has its pulls' totals for a community, not the peers"],
            ["Budget used, records, files, database and home sizes", "A line a day and a line an hour, read from the node"],
        ],
    )
    # How well the hourly lines explain the pulls: was the source listed?
    listed = unlisted = unknown = 0
    for name, got in run.arrived.items():
        node = run.by_name[name]
        if node["role"] == "visitor":
            continue
        mine = {line["at_ms"] // HOUR: line for line in run.hours[name]}
        for rid, (at, peer) in got.items():
            r = run.records.get(rid)
            if r is None or r["kind"] != "reply" or at < run.from_ms:
                continue
            if peer is None:
                unknown += 1
                continue
            sets = []
            for h in (at // HOUR - 1, at // HOUR):
                line = mine.get(h)
                if line:
                    sets.append({run.by_endpoint.get(p) for c in line["communities"] for p in c.get("peers", [])})
            if not sets:
                unknown += 1
            elif any(peer in s for s in sets):
                listed += 1
            else:
                unlisted += 1
    total = listed + unlisted + unknown
    print(
        f"**How far the hourly lines explain the pulls.** Of {total} replies and reactions a node's log says it stored: "
        f"{listed} ({pct(listed, total)}) came from a node the receiver listed at the hour's end before or after; "
        f"{unlisted} ({pct(unlisted, total)}) came from a node on neither line (a peer listed for less than the hour, a try of a lead, "
        f"or a pull an announcement brought); {unknown} had no hourly line to compare or no peer on the log."
    )
    print()
    # Who actually serves: how concentrated the fetches are.
    served = collections.Counter()
    for (_, peer), n in run.fetches.items():
        served[peer] += n
    total = sum(served.values())
    if total:
        top = served.most_common(5)
        print(
            f"**Who the records came from (pulls).** {total} records of every kind were stored from a peer. "
            f"The five nodes most fetched from sent {pct(sum(n for _, n in top), total)} of them: "
            + ", ".join(f"{name} {pct(n, total)}" for name, n in top)
            + f". {sum(1 for n in run.subscribers if served[n['name']] == 0)} of {len(run.subscribers)} subscribers' nodes were never fetched from."
        )
        print()


def budget(run):
    print("## 4. The community's budget as used, the disk, and the first storage pressure")
    print()
    print(
        "From the line a node writes each day. **Budget used** is what the node counts against the community's room: "
        "its records and the copies of files it holds. **Disk** is the node's whole home on the filesystem and its database file."
    )
    print()
    rows = []
    days = sorted({line["day"] for n in run.subscribers for line in run.days[n["name"]]})
    every = max(1, len(days) // 12)
    shown = [d for i, d in enumerate(days) if i % every == 0 or d == days[-1]]
    for community in run.communities:
        for day in shown:
            used, room, recs, disc, held, db, home, files = [], [], [], [], [], [], [], []
            for n in run.subscribers:
                if n["community"] != community:
                    continue
                for line in run.days[n["name"]]:
                    if line["day"] != day:
                        continue
                    for c in line["communities"]:
                        used.append(c["share_bytes"])
                        room.append(c["room_bytes"])
                        recs.append(c["records_bytes"])
                        disc.append(c["discussion_bytes"])
                        held.append(c["held_bytes"])
                        files.append(c["files"])
                    db.append(line["db_bytes"])
                    home.append(line["home_bytes"])
            if not used:
                continue
            mib = lambda v: f"{statistics.median(v) / 2**20:.1f}"
            rows.append(
                [
                    community,
                    day,
                    len(used),
                    mib(room),
                    mib(used),
                    f"{max(used) / 2**20:.1f}",
                    pct(statistics.median(used), statistics.median(room)),
                    mib(recs),
                    mib(disc),
                    mib(held),
                    f"{statistics.median(files):.0f}",
                    mib(db),
                    mib(home),
                    f"{max(home) / 2**20:.1f}",
                    f"{statistics.median(home) / max(1, statistics.median(used)):.2f}",
                ]
            )
    table(
        [
            "Community",
            "Day",
            "Nodes",
            "Room, MiB (median)",
            "Budget used, MiB (median)",
            "Most",
            "Of the room",
            "Records, MiB",
            "Of them discussion",
            "Files held, MiB",
            "Files (median)",
            "Database file, MiB",
            "Home on disk, MiB (median)",
            "Most",
            "Disk for each byte of budget",
        ],
        rows,
    )
    # What left, and the first time.
    kinds = collections.Counter()
    first = {}
    first_kind = {}
    for name, rows_ in run.gone.items():
        for g in rows_:
            key = (g["kind"], g["why"], g.get("part") or "")
            kinds[key] += 1
            # A receipt past a placement's four, and a reply let go with
            # what it waited for, go by their own rules whatever the room.
            if g["kind"] in ("receipt", "waiting"):
                continue
            if name not in first or g["at_ms"] < first[name]:
                first[name] = g["at_ms"]
                first_kind[name] = key
    print("**What left a node, by the node's own rows** (kind, why, whose part). A receipt past a placement's four goes at the round's fit: that is the rule for receipts, not pressure. A reply that waited goes when what it waited for isn't taken: not pressure either.")
    print()
    table(["Kind", "Why", "Part", "Times"], [[k, w, p or "–", n] for (k, w, p), n in sorted(kinds.items(), key=lambda kv: -kv[1])])
    behind_first = {}
    horizon_first = {}
    for n in run.subscribers:
        base = None
        for line in run.hours[n["name"]]:
            for c in line["communities"]:
                if base is None:
                    base = c.get("horizon_ms")
                if c.get("behind") and n["name"] not in behind_first:
                    behind_first[n["name"]] = line["at_ms"]
        for line in run.days[n["name"]]:
            if line.get("horizon_on", 0) > 0 and n["name"] not in horizon_first:
                horizon_first[n["name"]] = line["day"]
    print("**The first storage pressure,** each community:")
    print()
    rows = []
    for community in run.communities:
        names = [n["name"] for n in run.subscribers if n["community"] == community]
        gone_at = sorted((first[x], x) for x in names if x in first)
        behind_at = sorted((behind_first[x], x) for x in names if x in behind_first)
        horizon_at = sorted((horizon_first[x], x) for x in names if x in horizon_first)
        rows.append(
            [
                community,
                len(names),
                f"{run.when(gone_at[0][0])} ({gone_at[0][1]}: {' '.join(first_kind[gone_at[0][1]])})" if gone_at else "never",
                len(gone_at),
                f"day {horizon_at[0][0]} ({horizon_at[0][1]})" if horizon_at else "never",
                len(horizon_at),
                f"{run.when(behind_at[0][0])} ({behind_at[0][1]})" if behind_at else "never",
                len(behind_at),
            ]
        )
    table(
        [
            "Community",
            "Nodes",
            "First record or copy let go for room",
            "Nodes that let something go",
            "First horizon pushed",
            "Nodes whose horizon was pushed",
            "First hour behind",
            "Nodes ever behind",
        ],
        rows,
    )
    # By day: what went, replies and copies apart.
    per_day = collections.defaultdict(collections.Counter)
    per_day_bytes = collections.defaultdict(collections.Counter)
    for name, rows_ in run.gone.items():
        for g in rows_:
            if g["kind"] == "receipt":
                continue
            day = (g["at_ms"] - run.t0) // DAY
            key = f"{g['kind']} ({g['why']}{', ' + g['part'] if g.get('part') else ''})"
            per_day[day][key] += g.get("count", 1)
            per_day_bytes[day][key] += g.get("bytes", 0)
    if per_day:
        keys = sorted({k for c in per_day.values() for k in c})
        print("**What went for room, by day** (times; MiB), receipts aside:")
        print()
        ds = sorted(per_day)
        every = max(1, len(ds) // 15)
        table(
            ["Day"] + keys,
            [[d] + [f"{per_day[d][k]}; {per_day_bytes[d][k] / 2**20:.1f}" if per_day[d][k] else "–" for k in keys] for i, d in enumerate(ds) if i % every == 0 or d == ds[-1]],
        )


def behind_class(c):
    fixed = max(0, c["records_bytes"] - c.get("gives_bytes", 0))
    room = c["room_bytes"]
    could = max(0, room - fixed)
    wants = max(SMALL_RECORD, room // 10)
    tried = c.get("tried_bytes")
    if room > 0 and fixed + SMALL_RECORD > room:
        return "no room"
    if room > 0 and could < wants:
        return "waits for a tenth"
    if tried is not None and could < tried + wants:
        return "tried with this room"
    if c.get("behind_before") is False:
        return "fell behind in the round before"
    return "not accounted for"


def retry(run):
    print("## 5. Waiting for a tenth of the room")
    print()
    print(
        "From hourly lines. A node that is behind starts its lists over when a tenth of its room more than at its last try "
        "could be made. Each hour's end at which a node was behind is put in the judge's kinds. A stretch is consecutive hours "
        "of one node behind; what it lacked is counted from the harness's register against the node's own log of what it stored."
    )
    print()
    classes = collections.Counter()
    stretches = []
    total_hours = 0
    for n in run.subscribers:
        stretch = None
        for line in run.hours[n["name"]]:
            for c in line["communities"]:
                total_hours += 1
                if c.get("behind"):
                    kind = behind_class(c)
                    classes[kind] += 1
                    if stretch is None:
                        stretch = dict(node=n, start=line["at_ms"], hours=0, kinds=collections.Counter(), end=None)
                    stretch["hours"] += 1
                    stretch["kinds"][kind] += 1
                    stretch["last"] = line["at_ms"]
                elif stretch is not None:
                    stretch["end"] = line["at_ms"]
                    stretches.append(stretch)
                    stretch = None
        if stretch is not None:
            stretches.append(stretch)
    if not classes:
        print(f"No node was behind at any of {total_hours} hours' ends: no node waited for room.")
        print()
        return
    table(["Kind", "Node-hours", f"Of {total_hours}"], [[k, n, pct(n, total_hours)] for k, n in classes.most_common()])
    waited = [s for s in stretches if s["kinds"]["waits for a tenth"] or s["kinds"]["tried with this room"]]
    ended = [s for s in waited if s["end"] is not None]
    print(
        f"**Stretches behind:** {len(stretches)} on {len({s['node']['name'] for s in stretches})} nodes. "
        f"{len(waited)} of them had hours waiting for a tenth or tried with the room they had: "
        f"{mid([s['hours'] for s in waited])} hours at the median, {most([s['hours'] for s in waited])} at the most; "
        f"{len(ended)} ended with the node no longer behind, {len(waited) - len(ended)} lasted to the run's end."
    )
    print()
    # What a node lacked while behind: records of its community's other
    # kinds (not discussion), signed during the stretch.
    rows = []
    lacked_all = collections.Counter()
    came_later = []
    for s in sorted(waited, key=lambda s: -s["hours"])[:12]:
        n = s["node"]
        until = s["end"] or run.end_ms
        lacked = collections.Counter()
        signed = collections.Counter()
        for r in run.records.values():
            if run.community_id.get(r["community"], r["community"]) != n["community"]:
                continue
            if not (s["start"] - HOUR <= r["published_ms"] <= until):
                continue
            if run.by_identity.get(r["author"], {}).get("name") == n["name"]:
                continue
            signed[r["kind"]] += 1
            got = run.arrived[n["name"]].get(r["id"])
            if got is None or got[0] > until:
                lacked[r["kind"]] += 1
                lacked_all[r["kind"]] += 1
                if got is not None:
                    came_later.append((got[0] - until) / HOUR)
        rows.append(
            [
                n["name"],
                n["role"],
                run.when(s["start"]),
                s["hours"],
                ", ".join(f"{k} {v}" for k, v in s["kinds"].most_common()),
                "the run's end" if s["end"] is None else "room again",
                ", ".join(f"{k} {lacked[k]} of {signed[k]}" for k in sorted(signed)) or "nothing was signed",
            ]
        )
    print("The longest:")
    print()
    table(["Node", "Role", "Behind from", "Hours", "Hours by kind", "Ended with", "Signed meanwhile and not stored by its end, by kind"], rows)
    if came_later:
        print(
            f"Of those, {len(came_later)} were stored after the stretch ended: {mid(came_later)} hours after at the median, {most(came_later)} at the most."
        )
        print()


def unknown_asks(run):
    print("## 6. Asks for records the harness's register doesn't hold")
    print()
    print(
        "The register lists a record once the harness wrote it or a node's thread showed it at a day's end. "
        "A node's log may ask for an ID that isn't there. From pulls and the nodes' rows of what left them."
    )
    print()
    never = {}
    for rid, asks in run.asked_unknown.items():
        missing = [(n, at, p) for n, at, p in asks if n not in run.came_any.get(rid, ())]
        if missing:
            never[rid] = missing
    kinds = collections.Counter(run.came_kind.get(rid, "never came to any node") for rid in never)
    asked_kinds = collections.Counter(run.came_kind.get(rid, "never came to any node") for rid in run.asked_unknown)
    print(
        f"{len(run.asked_unknown)} IDs outside the register were asked for ({', '.join(f'{k} {v}' for k, v in asked_kinds.most_common())}). "
        f"{len(never)} of them were asked for by a node they never came to: {', '.join(f'{k} {v}' for k, v in kinds.most_common()) or 'none'}."
    )
    print()
    if not never:
        return
    gone_at = collections.defaultdict(dict)
    for name, rows_ in run.gone.items():
        for g in rows_:
            if g.get("id") in never:  # a copy of a file that went has no ID
                gone_at[g["id"]][name] = (g["at_ms"], g["why"], g["kind"])
    same_round = other = 0
    rows = []
    for rid, missing in sorted(never.items()):
        came_to = len(run.came_any.get(rid, ()))
        left = len(gone_at[rid])
        for n, at, peer in missing:
            went = gone_at[rid].get(peer)
            if went is not None and abs(went[0] - at) <= ROUND:
                same_round += 1
                what = f"{peer} let it go {abs(went[0] - at) / 1000:.1f} s {'before' if went[0] <= at else 'after'} the ask ({went[1]})"
            else:
                other += 1
                what = f"{peer} has no row of letting it go in that round" if went is None else f"{peer} let it go {(at - went[0]) / 60000:.0f} minutes before"
            if len(rows) < 16:
                rows.append([rid[:8], run.came_kind.get(rid, "?"), came_to, left, n, run.when(at), what])
    table(["Record", "Kind", "Nodes it came to", "Nodes it left", "Asked by", "At", "The node asked"], rows)
    print(
        f"Of {same_round + other} such asks, {same_round} were of a node that let the record go within the same round as the ask, "
        f"and {other} were not."
    )
    print()


def round_cost(run):
    print("## 7. What a node's round costs as the days go by")
    print()
    print(
        "From each node's own log of its rounds, in wall time on the simulator's machine, where every node's round runs at once: "
        "a round's time is its own work and its waits for the others. The pulls are its asks of its peers; the walk is the pass over "
        "the community's records that follows; worker questions are stage 5.6's."
    )
    print()
    days = sorted({d for _, d in run.round_cost})
    every = max(1, len(days) // 15)
    rows = []
    for community in run.communities:
        for i, day in enumerate(days):
            if i % every and day != days[-1]:
                continue
            c = run.round_cost.get((community, day))
            if not c or not c[0]:
                continue
            held = [line["replies"] for n in run.subscribers if n["community"] == community for line in run.days[n["name"]] if line["day"] == day]
            db = [line["db_bytes"] for n in run.subscribers if n["community"] == community for line in run.days[n["name"]] if line["day"] == day]
            rows.append(
                [
                    community,
                    day,
                    c[0],
                    f"{c[1] / c[0]:.0f}",
                    f"{c[2] / c[0]:.0f}",
                    f"{c[4] / c[0]:.0f}",
                    f"{c[3] / c[0]:.1f}",
                    f"{c[5]:.0f}",
                    "–" if not held else f"{statistics.median(held):.0f}",
                    "–" if not db else f"{statistics.median(db) / 2**20:.1f}",
                ]
            )
    table(
        ["Community", "Day", "Rounds", "Mean round, ms", "Of it the pulls", "The walk", "Worker questions", "Longest round, ms", "Replies held (median node)", "Database file, MiB"],
        rows,
    )
    run_days = list(lines(os.path.join(run.d, "run.jsonl")))
    if run_days:
        every = max(1, len(run_days) // 15)
        print("**The whole world, a test day** (the simulator's process):")
        print()
        table(
            ["Day", "Nodes", "Wall, s", "Processor, s", "Memory at the most, MiB"],
            [
                [r["day"], r["nodes"], f"{r['wall_secs']:.0f}", f"{r['cpu_secs']:.0f}", f"{r['peak_memory'] / 2**20:.0f}"]
                for i, r in enumerate(run_days)
                if i % every == 0 or i + 1 == len(run_days)
            ],
        )


def left_waiting(run):
    """Replies a node's log says came and waited, and names no more."""
    import bisect
    import sqlite3

    print("## 8. Replies a node logged as waiting, and never again")
    print()
    print(
        "The judge's mark \"a reply offered is a reply taken\" reads a node's log alone. A reply that waits (for a voucher "
        "the node hasn't walked yet, or for its thread to be shown) is looked at again by the node's round, and that "
        "path writes no line: stored, or not held for a reason, the log says neither. So each such reply is looked "
        "up here in the node's own database at the run's end, and its storing is bounded by the next record the "
        "log does say was stored (the database numbers records in the order it stored them)."
    )
    print()
    rows, total = [], collections.Counter()
    unheld = []
    again = collections.Counter()
    for n in run.subscribers:
        name = n["name"]
        waiting, stored_at, walks = {}, {}, []
        for line in lines(os.path.join(run.dir_of(name), "events.jsonl")):
            e = line.get("event")
            if not isinstance(e, dict):
                continue
            kind, v = next(iter(e.items()))
            if kind == "Came":
                as_ = v["came_as"]
                if as_ == "Waiting":
                    if v.get("kind") == "reply":
                        waiting[v["id"]] = v["at_ms"]
                else:
                    # Came again and was decided: the log has its answer,
                    # late, and the judge doesn't read it as one.
                    if waiting.pop(v["id"], None) is not None and v.get("kind") == "reply":
                        again[as_ if isinstance(as_, str) else next(iter(as_))] += 1
                    if isinstance(as_, dict) and "Stored" in as_:
                        stored_at.setdefault(v["id"], v["at_ms"])
            elif kind in ("Woke", "WaitedOut"):
                waiting.pop(v["id"], None)
                if kind == "Woke" and isinstance(v["came_as"], dict) and "Stored" in v["came_as"]:
                    stored_at.setdefault(v["id"], v["at_ms"])
            elif kind == "Walked":
                walks.append((v["at_ms"], v["more"]))
        if not waiting:
            continue
        went = collections.defaultdict(list)
        for g in run.gone.get(name, ()):
            if g.get("kind") == "waiting":
                went[g["id"]].append(g["at_ms"])
        home = os.path.join(run.d, "homes", name.lower(), "osp.db")
        if not os.path.exists(home):
            rows.append([name, len(waiting), "no home kept", "–", "–", "–", "–"])
            continue
        db = sqlite3.connect(f"file:{home}?mode=ro&immutable=1", uri=True)
        logged = sorted((seq, stored_at[i]) for i, seq in db.execute("SELECT id, seq FROM community_records") if i in stored_at)
        seqs = [s for s, _ in logged]
        held = let_go = late = 0
        bounds, rounds_walking = [], []
        for rid, came in waiting.items():
            row = db.execute("SELECT seq FROM community_records WHERE id = ?1", (rid,)).fetchone()
            if row is None:
                if any(t >= came for t in went.get(rid, ())):
                    let_go += 1
                else:
                    unheld.append((name, rid, came))
                continue
            held += 1
            j = bisect.bisect_left(seqs, row[0])
            if j < len(logged):
                bounds.append(max(0.0, (logged[j][1] - came) / 60000))
            # The rounds the node's walk of its vouchers still had more to do, from the reply's coming.
            more = 0
            for at, m in walks:
                if at >= came:
                    if not m:
                        break
                    more += 1
            rounds_walking.append(more)
        total.update(waiting=len(waiting), held=held, let_go=let_go)
        rows.append(
            [
                name,
                len(waiting),
                held,
                let_go,
                len(waiting) - held - let_go,
                f"{mid(bounds)} / {most(bounds)}" if bounds else "–",
                most(rounds_walking) if rounds_walking else "–",
            ]
        )
    if not rows:
        print("None: every reply a node logged as waiting has a later line.")
        print()
        return
    table(
        [
            "Node",
            "Logged waiting, no later line",
            "In its database at the end",
            "Let go while waiting (its rows say)",
            "Neither",
            "Minutes to the next logged storing after it: median / most",
            "Rounds its walk had more to do: most",
        ],
        rows,
    )
    print(
        f"In all {total['waiting']}: {total['held']} held at the end, {total['let_go']} let go by the node's rows, "
        f"{len(unheld)} neither. The minutes are an upper bound: nothing else was stored on the node between."
    )
    print()
    if again:
        print(
            "Beside those, replies logged as waiting that came again later and were decided then, which the judge "
            f"also counts as waiting to the end: {', '.join(f'{k} {v}' for k, v in again.most_common())}. "
            "\"Had\" is a reply the round had stored meanwhile; \"NotHeld\" one the node doesn't hold for a reason of the rules."
        )
        print()
    for name, rid, came in unheld[:20]:
        r = run.records.get(rid, {})
        author = run.by_identity.get(r.get("author"), {}).get("name", "?")
        later = []
        for line in lines(os.path.join(run.dir_of(name), "events.jsonl")):
            e = line.get("event")
            if isinstance(e, dict) and "Came" in e and e["Came"]["id"] == rid and e["Came"]["at_ms"] > came:
                as_ = e["Came"]["came_as"]
                later.append(as_ if isinstance(as_, str) else next(iter(as_)))
        print(
            f"- {name}, reply {rid[:8]} by {author}, signed {run.when(r['published_ms']) if r else '?'}, came {run.when(came)}: "
            f"not in the database at the end; later lines for it: {dict(collections.Counter(later)) or 'none'}"
        )
    if unheld:
        print()


def stopped_showing(run):
    """The posts the judge says stopped being shown: what the node holds of each."""
    import re
    import sqlite3

    path = os.path.join(run.d, "marks.json")
    if not os.path.exists(path):
        return
    mark = next((m for m in json.load(open(path))["marks"] if m["key"] == "stays_shown"), None)
    if not mark or not mark.get("examples"):
        return
    print("## 9. Posts that stopped being shown")
    print()
    print(
        "ADR 0049: a placement taken on its author's authority is shown for 72 hours from its date, and no longer "
        "if two receipts haven't come by then. The judge's mark has no such exception. Each of its examples "
        f"({mark['failed']} failed), from the node's database at the run's end:"
    )
    print()
    rows = []
    for ex in mark["examples"]:
        m = re.match(r"(\S+) on day (\d+): thread ([0-9a-f]+)", ex)
        if not m:
            rows.append([ex, "–", "–", "–", "–", "–", "–"])
            continue
        name, day, post = m.group(1), int(m.group(2)), m.group(3)
        home = os.path.join(run.d, "homes", name.lower(), "osp.db")
        if not os.path.exists(home):
            rows.append([name, post, "no home kept", "–", "–", "–", "–"])
            continue
        db = sqlite3.connect(f"file:{home}?mode=ro&immutable=1", uri=True)
        for pid, author, published, shown, confirmed in db.execute(
            "SELECT id, author, published_ms, shown, confirmed FROM community_placements WHERE post LIKE ?1", (post + "%",)
        ):
            receipts = db.execute("SELECT COUNT(*) FROM community_receipts WHERE placement = ?1", (pid,)).fetchone()[0]
            elsewhere = 0
            for other in run.subscribers:
                o = os.path.join(run.d, "homes", other["name"].lower(), "osp.db")
                if other["name"] != name and os.path.exists(o):
                    odb = sqlite3.connect(f"file:{o}?mode=ro&immutable=1", uri=True)
                    elsewhere += odb.execute("SELECT COUNT(*) FROM community_placements WHERE id = ?1", (pid,)).fetchone()[0]
            rows.append(
                [
                    name,
                    post,
                    run.by_identity.get(author, {}).get("name", "?"),
                    run.when(published),
                    f"{((run.t0 + (day + 1) * DAY) - published) / HOUR:.0f}",
                    f"{receipts}; {'confirmed' if confirmed else 'not confirmed'}; {'shown' if shown else 'not shown'}",
                    elsewhere,
                ]
            )
    table(
        ["Node", "Post", "Placed by", "Placement dated", "Hours from then to the end of the day it stopped", "Receipts held; at the end", "Other nodes holding the placement"],
        rows,
    )


def files_at_the_end(run, kept_from):
    """Who holds the files of placed posts when the run ends, by when they were posted."""
    import sqlite3

    print("## 10. Copies of placed posts' files at the run's end")
    print()
    print(
        "From the harness's log of what was written, placed, withdrawn and deleted, and each node's own table of the "
        "files it holds, read from its database at the run's end. A file of a post that was never placed, or was "
        "deleted or withdrawn, is left out: nodes aren't to keep those."
    )
    print()
    files, placed, gone = {}, set(), set()
    sources = [os.path.join(run.d, "harness.jsonl")]
    if kept_from:
        sources.insert(0, os.path.join(kept_from, "harness.jsonl"))
    for i, path in enumerate(sources):
        for line in lines(path):
            kind, v = next(iter(line.items()))
            if not isinstance(v, dict):
                continue
            # The world copied goes on after the copy's day: only what came before it counts.
            if kept_from and i == 0 and v.get("at_ms", 0) >= run.from_ms:
                continue
            if kind == "wrote" and v.get("file_bytes", 0) > 0:
                for b in v.get("blobs", ()):
                    files[b] = (v["at_ms"], v["post"], run.by_name.get(v["node"], {}).get("community"))
            elif kind == "signed":
                placed.add(v["post"])
            elif kind in ("deleted_post", "withdrew"):
                gone.add(v["post"])
    rows = []
    for community in run.communities:
        names = [n["name"] for n in run.subscribers if n["community"] == community and n["name"] not in run.left]
        holders = collections.Counter()
        there = 0
        for name in names:
            home = os.path.join(run.d, "homes", name.lower(), "osp.db")
            if not os.path.exists(home):
                continue
            there += 1
            db = sqlite3.connect(f"file:{home}?mode=ro&immutable=1", uri=True)
            for (blob,) in db.execute("SELECT blob FROM community_use WHERE fetched_ms IS NOT NULL"):
                holders[blob] += 1
        spans = collections.defaultdict(list)
        for blob, (at, post, c) in files.items():
            if c == community and post in placed and post not in gone:
                spans[(at - run.t0) // DAY // 5 * 5].append(holders[blob])
        for day in sorted(spans):
            h = spans[day]
            rows.append(
                [
                    community,
                    f"{day} to {day + 4}",
                    there,
                    len(h),
                    sum(1 for x in h if x == 0),
                    sum(1 for x in h if 0 < x < 3),
                    sum(1 for x in h if x >= 3),
                    mid(h),
                    min(h),
                ]
            )
    if not rows:
        print("No placed post had a file.")
        print()
        return
    table(
        ["Community", "Posted, days", "Nodes there at the end", "Files", "Held by no node", "By 1 or 2", "By 3 or more", "Holders: median", "Least"],
        rows,
    )


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    run = Run(sys.argv[1])
    kept_from = sys.argv[sys.argv.index("--kept-from") + 1] if "--kept-from" in sys.argv else None
    subs = collections.Counter(n["community"] for n in run.subscribers)
    print(f"# Beyond the report: {os.path.basename(os.path.normpath(sys.argv[1]))}")
    print()
    print(
        f"{len(run.subscribers)} subscribers' nodes ({', '.join(f'{c} {n}' for c, n in sorted(subs.items()))}), "
        f"from {run.when(run.from_ms)} to {run.when(run.end_ms)}; {sum(1 for _ in replies(run))} replies and reactions not taken back."
    )
    print()
    by_age(run)
    on = lists(run)
    pulls_and_lines(run, on)
    budget(run)
    retry(run)
    unknown_asks(run)
    round_cost(run)
    left_waiting(run)
    stopped_showing(run)
    files_at_the_end(run, kept_from)


if __name__ == "__main__":
    main()
