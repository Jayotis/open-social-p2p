# ADR 0023: Followers keep working together

**Status:** Proposed (2026-11-08), revised 2026-11-29 for P12 (below). Planning [ADR 0017](0017-one-hop-forwarding.md)'s stage A showed that, under the accepted rules, two followers of one creator almost never deal with each other on 3 different days. So they never earn a direct link, and hops can't start. The [hops model](../testing/hops-model.md) (2026-11-09) then missed this record's marks 4 and 6, and it wasn't accepted as it stood. Not built.

Revised 2026-11-29, the maintainer's decision: **partners first, and nothing else**, kept for each swarm so that P12's communities can use them.

- **Partners are kept for each swarm,** the followers of one node: a creator, or a resharer that hosts (doc 13). A P12 community can be a swarm of its own. Partners for one swarm are never asked about another's posts.
- **Each direction is recorded on its own,** with the days it happened on. P12's community standing counts checked work done for the member who vouches ([below](#what-p12-uses)), and the model found partners mostly work one way.
- **Dropped: the creator's node naming first the followers whose checks passed on the most days.** It depended on ADR 0018's spot checks, which aren't built, and in the model it made newcomers serve their first copy after a median 15.3 days, against 3.2 (mark 6). Kim's node names followers as it does now.
- **Dropped: middle turns going back to machines that did one.** [ADR 0043](0043-the-media-plane-before-the-alpha.md)'s probation places took its place (`picks.rs`): each viewer keeps 2 machines that finished a middle job for it, and gives each a middle turn once a day until it earns standing or 30 days pass.
- **Mark 4** (follower pairs earning direct links) waits for [ADR 0018](0018-earned-direct-connections.md), which isn't built. Partners don't earn anything by themselves: they make the repeated work that ADR 0018 and P12 count.

## Context

Kim posts a video, and her 300 followers fetch it ([doc 13](../13-hosting-roles-and-follower-swarm.md#how-a-post-spreads)):

1. Each follower's node waits a random moment in the next 10 minutes, then asks Kim's node who holds a copy (`WhoHosts`).
2. Kim's node names up to 6 followers that told it they hold one (`Hosting`) and sent it a piece it checked. It picks them at random, putting those it heard from in the last 5 minutes first. The first followers to ask find no copies and fetch from Kim.
3. Jimmy fetches from up to 3 of those named at once (`MAX_SOURCES` in `store.rs`), and from Kim last. Then he tells Kim's node he holds a copy, and is named to others.
4. Jimmy uses the names for that download only. For Kim's next post he asks again, and gets 6 others at random.

Kim sends 20 to 25 copies, and her followers send the other 275 or so to one another ([B8](../testing/b8-creator-upload.md#results)). They work for each other all the time, but seldom for the same follower twice. Jimmy and Alice deal with each other on about 1 post in 100. With a post every 2 days, the chance that they do so on 3 different days in a month is about 1 in 2,400.

Every rule that counts repeated, checked work stalls on that:

- **ADR 0018's layers** need work on 3 different days in the last 30.
- **ADR 0022's lists and introductions** need the same, from one machine.
- **P12's community standing** (in draft): a subscriber becomes a Reader with useful, checked community work for two established members, on at least 3 separate days in a rolling 30-day window, which they vouch for. Community content is fetched by its subscribers much as Kim's followers fetch her posts, so the same random naming would stall it the same way.

Doc 13 left this open: "The downloading node then picks sources using its peer assessment ([doc 12](../12-peer-reciprocity-and-recognition.md)); for now, in the order given." [ADR 0011](0011-measuring-peers.md)'s record counts each peer's work, but nothing uses it to choose.

## Options considered

- **Kim's node naming the same followers to Jimmy each time.** It gets pairs to meet again, but makes the creator's node the matchmaker for every pair of her followers, and Jimmy's own record plays no part. Rejected.
- **Jimmy telling Kim's node whom he'd like named.** Kim's node would learn which of her followers work with which: a map of who fetches from whom, kept by one node, which is what [the review](../reviews/2026-10-21-review-of-docs-12-and-13.md)'s A1 found receipts gave away. Rejected.
- **Asking every peer Jimmy has worked with, whatever swarm they share.** A peer that doesn't follow Kim would learn that Jimmy wants her post. Rejected: partners are kept for each swarm.
- **Kim's node naming first the followers that passed her checks on the most days.** In the first draft. Dropped 2026-11-29, as above.
- **Jimmy trying first the followers he has worked with, and keeping a place for others.** First-hand, as every rule of ADRs 0016 to 0018 is. Chosen.

## Decision

### A swarm

A **swarm** is the set of nodes that may be named to one another for one node's posts: the followers of a creator, or of a resharer that hosts (doc 13: "a node is named only to nodes that follow the same node it does"). A P12 community's subscribers are a swarm too, once that design says who's in it and who names them. Partners are kept for each swarm, and a node in several swarms has partners in each.

**For a creator's posts, the swarm is keyed by the media's author** (the maintainer, 2026-11-29). When Jimmy sends Alice part of Kim's video, his node knows the file is Kim's, not which tracker named him to Alice, Kim's node or a resharer's. The author is the one key both sides know. So a resharer's followers fetching Kim's posts are in Kim's swarm. A community's ID goes in the same place later.

### Partners

- **A partner** is a node of the same swarm with a completed download, every chunk checked, from it or to it, of that swarm's media. When Jimmy serves Alice, Alice checks every chunk and credits Jimmy in her own record; when Alice serves Jimmy, Jimmy credits Alice in his. Neither tells the other: no receipt leaves a node.
- **At most 4 partners for each swarm** (a starting value), keeping those with the most work done, both directions together. One that sends bad data stops being a partner, and isn't one again for 30 days.
- **Not a partner:** the author's own nodes, the nodes Jimmy follows, and the hosts their posts name, such as a resharer that hosts. Everyone asks those, so they're asked last, as now, and take no partner's place.
- **Partners fade** with ADR 0011's record (half every 14 days), so one that stops serving drops out.
- **Each direction is kept apart:** for each partner, the faded bytes it served Jimmy and Jimmy served it, and the days in the last 30 on which each happened, as ADR 0018 counts its layers. Days, not times: the record still holds no blobs and no times of day.

### Fetching

1. Kim posts again. Jimmy's node waits its random moment, as now: that spreads the first fetches, so Kim sends 25 copies, not 300.
2. It asks Kim's node `WhoHosts`, as now, and puts its partners for Kim's swarm first among the nodes it fetches from at once.
3. It fetches from a partner in 1 of its 3 places. The other 2 go to nodes Kim's node named that Jimmy hasn't worked with, if there are any, so the swarm keeps mixing and newcomers get picked. (First built with partners in 2 places: in the gate run of 2026-11-29, fewer followers served the fifth post than without partners, 68 to 78, below mark 3's 90%.)
4. If a partner is busy or doesn't hold the file yet, the nodes Kim named take its place. If nobody holds it yet, Jimmy fetches from Kim within her upload limits, or tries again as copies spread, as now.

- **No question of its own** (the maintainer, 2026-11-29, in place of a first draft's "do you hold this?" request with a 2-second wait). The download is the question: a partner without the file answers as for any file it doesn't have, and gives its place at once to the next node. A node that shares what it prefetches serves it to anyone who asks already, so a question of its own would hide nothing more, and no message changes.
- **Kim's node names followers as it does now.** It isn't told who Jimmy's partners are, and nothing about partners changes what it names.
- **Who has the file first changes with each post,** as each follower's wait is drawn afresh. So work goes both ways when speeds allow. A fast follower serving a slow one more often is how the swarm should work, so how evenly it goes is measured, not required.

### What P12 uses

P12's communities (in draft) can read, from Jimmy's own record:

- **which subscribers of a community did checked work for him, on which of the last 30 days,** toward the vouchers he may issue as an established member. Only the direction "served Jimmy" counts there; work Jimmy did for them is theirs to count.
- **his partners for the community's swarm,** to fetch its threads' media first from those he worked with.

How a vouch is built from that record, and who may issue one, is P12's to decide. This record gives only the counting, and keeps it on the node: the record never leaves it, as ADR 0011 requires.

### Why

A node should prefer machines that worked for it over strangers (the maintainer, 2026-11-08). The preference is first-hand: Jimmy tries Alice first because of downloads he checked, not because anyone said so. It turns the work followers already do for one another into the repeated work that ADR 0018's layers and P12's community standing count.

## Consequences

- **Pairs work together again,** among the nodes of one swarm, which is where the swarm's bytes go. The model expected about 2 posts in 5 in each direction, but found most pairs work one way: whoever is faster, or wakes earlier, keeps serving. The gate measures it.
- **A fast host is picked once and kept,** which is what it's for: a fast server that keeps serving well is a benefit to Kim's followers, not a threat in itself. An operator would pay for its partner places with real upload to Kim's swarm, served and checked. Each follower's cap (4 partners for a swarm) bounds how many places one operator gets. What it can earn through them is ADR 0018's and P12's to bound.
- **Load.** Partners share the work they'd share anyway. A busy one refuses as now, and Kim's names fill in. The model found busy refusals at most 1.18 times those under the old rules (mark 5, met). The places for others keep newcomers getting picked, and keeps the swarm from splitting: in the model, one group of partners held all 430 followers (mark 6's first half, met).
- **Privacy.** Jimmy asking a partner whether it holds a file tells it he wants that post now, which it could guess, as a node of the same swarm. As partners are kept for each swarm, he never asks a node outside it. Jimmy's node holds which nodes of each swarm he worked with, as faded totals and days. Someone who copies its disk learns that, and the list of whom he follows is there already.
- **Changes to accepted records:** ADR 0011's record gains, for each peer, the swarms it was a partner in, with each direction's faded bytes and days. Doc 13's "for now, in the order given" becomes partners first. A node used the nodes a creator's node named "for this download only, not remembered": Jimmy now keeps those he worked with, for his own use, and still never passes them on. ADR 0018's layer 1 ("On record, nothing more") also gives a place among those tried first for the same swarm's posts. ADR 0017 and ADR 0022 don't change.

**Licensing.** No new dependency.

## Building it

| Step | Work | Gate |
| --- | --- | --- |
| 1 | Done 2026-11-09: in ADR 0017's stage A model ([hops model](../testing/hops-model.md)) | Marks 4 and 6 missed, mark 5 met. Revised as above |
| 2 | Partners first, in the node: the record by swarm and direction, the places | Tests: a partner is made only by a completed, checked download, either way; at most 4 per swarm, the most work kept; bad data drops one; a partner without the file gives its place at once; two places go to nodes not worked with; a resharer that hosts isn't one. B8's swarm on the simulated network (`--swarm --net`) with several posts: its marks held; pairs working together again, each direction counted; and newcomers serving their first copy no later than before |
| 3 | P12's communities as swarms | P12's |

## Validation

The gates above, and ADR 0018's price check with an operator's fast hosts among Kim's followers, once ADR 0018 is built.

**Revisit** if the swarm splits into groups that don't reach one another, if partners are overloaded, if newcomers are picked less than before, or if an operator holds more partner places than its share of the hosting suggests.
