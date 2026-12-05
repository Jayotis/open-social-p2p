# ADR 0033: What the Universe may show

**Status:** Accepted (2026-11-14), the maintainer's decision the day it was proposed. Step P3 of the Product Alpha ([ADR 0030](0030-product-alpha-before-testers.md)). A new client request of [ADR 0008](0008-device-pairing-and-client-protocol.md); the node-to-node protocol is unchanged.

## Context

The Universe ([ADR 0034](0034-a-universe-in-levels.md)) draws what Kim's node knows: people, their posts, the machines it has met, and what it serves. That knowledge is spread across the node's tables, and some of it was given to Kim's node on terms. Circle nodes answer `PlaceWithin` only for their followers, and never pass it on ([ADR 0029](0029-vouchers-within-six-steps.md)). The peer record never leaves the node ([ADR 0011](0011-measuring-peers.md)). Machine names are tied to no person ([ADR 0015](0015-nodes-meet-first.md)).

Two dangers:

- the app reading the node's database directly, so every column becomes something the phone shows, and a screenshot then shares it;
- the Universe asking the network for more, so the map has something to draw.

## Decision

### 1. One request, built from an allowlist

The phone asks **`Universe { level, region, layers, since }`** and gets a **snapshot** ([ADR 0034](0034-a-universe-in-levels.md) sets its size). It goes only to Kim's paired devices, as every client request does. The node builds it from the fields below and nothing else. A test fails if a snapshot holds a field that isn't on this list.

### 2. The core rule

> The Universe shows what Kim's node already knows and is allowed to show Kim. It never makes the node publish anything new, or ask anyone anything new, just so there's something to draw.

Two things are allowed, and only these:

- **Public files, fetched as Kim would by opening them.** Profile pictures up close ([ADR 0032](0032-profiles-people-want-to-follow.md)), through a viewing identity, which tells nobody who Kim is.
- **A question Kim asked herself.** When she taps "How are we connected?" on a person, her node may ask that person's node for vouches that are already public, from a throwaway key, within that request's existing limits ([ADR 0037](0037-how-are-we-connected.md)).

Opening, panning or zooming the map, and anything the node does in the background to draw it, causes no new social query to any node.

### 3. What it may show

**People**

| Field | From | Why it may be shown | Review (2026-11-14) |
| --- | --- | --- | --- |
| identity key, name, picture hash | profiles the node holds | public, signed by them | `actor`, `name`, `picture`. Copied from the profile field by field: a profile also lists its nodes' endpoint IDs and media endpoints, which never reach the snapshot. The picture is read like any other file a device opens. |
| steps from Kim: 1 (her circle), 2 (whom her circle reshared), 3 (from her gathered side) | follows, trust, outboxes, `side_vouches` | Kim's own follows, and public signed acts | `step`: 0 for Kim, none for anyone else. Step 2 counts Kim's own reshares too. A person is shown only when the node holds their profile: those who vouched for Kim are, but those further back on her side aren't yet, as gathering it keeps only their vouches. Step 1 shows whom Kim follows and knows. That's her own data, but it's on screen (see Consequences). |
| follows them, is someone Kim knows | `follows`, `trust` | Kim's own data | `followed`, `known`. The same. |
| found through a directory, in words | `found_people` | already shown today | `found_through`. It names the directory's machine, a public role, never the person's own. |
| public edges: Alice reshared Jimmy, Jimmy credited Carol early | reshares in outboxes, `vouches`, `side_vouches` | public signed acts | `lines`: kind, from and to (each by their place in `people`, which keeps 600 lines small), how many in 90 days, and the newest's day. Each act's signature is checked again, and its signer must be `from`. Also read: reshares that came with directories' lists, and the credits Kim gave, her own acts. `PlaceWithin` answers are kept elsewhere and never read. |
| posts held, media held, last post (to the day) | `objects` | public; used for brightness | `posts`, `media`, `reshares`, `last_post`, the day only, in UTC, so no time of day hints at a time zone. |
| place, group, brightness | the tree grouped from the public lines above; the public sky | made from public lines and Kim's own follows; a sky place is a hash of the key | *Review (2026-11-14, P4):* `at`, `group`, `bright`. A placed person's `at` and `group` come only from the lines above and Kim's own follows and known people ([ADR 0034](0034-a-universe-in-levels.md) §1). Anyone else's `at` is a hash of their key, on the sky's ring, so it says nothing about who listed them. `bright` is made from `posts` and `reshares`, already shown. *Review (2026-11-15, P5):* `lit`, only with a layer that lights up ([ADR 0035](0035-exploring-the-universe.md) §1): their public posts, posts with a video, or reshares from the last 90 days that the node holds. Counts of what `posts`, `media` and `reshares` already show, narrowed to recent ones. |

**The tree and the sky** ([ADR 0034](0034-a-universe-in-levels.md))

| Field | From | Why it may be shown | Review (2026-11-14, P4) |
| --- | --- | --- | --- |
| a group: its ID, parent, size, brightness, place | the tree | made from the people's fields above | `groups`: `id`, `parent`, `from` (the group a new one split from), `people`, `bright`, `at`. A group is named by a number the node chose, never by anyone in it. |
| what's open, and the way up | the request | the device's own question | `region`, `path`: what the device asked to open, as group IDs, a person's key it already holds, or sky cells. |
| a sky cell: how many people, how many creators | the public sky | counts of people already shown one by one when zoomed in | `sky`: `level`, `x`, `y`, `people`, `creators`, `at`. A cell is cut from hashed places, so it groups no one. *Review (2026-11-15, P5):* a group's or cell's `lit` is the sum of its people's. |

**Machines**

| Field | From | Why it may be shown | Review (2026-11-14) |
| --- | --- | --- | --- |
| machine name, in words | `machines`, `map` | made to be shown; tied to no person | `words`. Never the key. The words come from 33 bits of it, so someone holding a list of machine keys could match them, which tells them only that Kim's node knows that machine. Kim's own machine is never in the list. |
| state: heard of, met, answered lately, faded | `machines` | coarse, Kim's own record | `state`. Met: answered within 3 days. Answered lately: known for a month and still answering. Faded: answered once, not lately. |
| runs a directory | directory lists read | public role | `directory`, from the machine's own signed record. |
| recent activity with Kim's node, in bands (none, some, a lot) | `machines` | Kim's own record, banded, never a score | `activity`: recent machine-protocol interaction with this node, from greetings it answered and records it passed on that checked out, faded, shown only in bands (below 1, below 20, more). It isn't work for the network: *work* and *contribution* are kept for carrying bytes, hosting and serving (P6). Machines and the peer record's nodes have different keys, so it comes from the machine record, not the peer record. |

**Content:** public posts, media and reshares the node holds or found, each placed with its author.

**Network:** totals only. Copies served, bytes served, posts hosted, people found through directories, as counts over a day or a week. And the recent events of [ADR 0036](0036-showing-what-the-network-does.md).

**Events** ([ADR 0036](0036-showing-what-the-network-does.md) §1). Its own request, `UniverseEvents { since }`, not in the snapshot. Each event has `seq`, `first` and `last` (to the minute), and `count`, the times it was summed into within an hour.

| Event | Fields | Why it may be shown | Review (2026-11-15, P6) |
| --- | --- | --- | --- |
| a directory read brought new people | `directory`, `people` | the directory's words, as `found_through`; a count of people then shown | Counts only people the node held no profile of. |
| a reshare of a post Kim's node holds | `from`, `author`, `post` | a public signed act, as `lines` | Only one made in the last day, of a post the node held already: following someone or a restore brings old reshares, which aren't anyone resharing now. |
| media fetched | `author`, `post`, `bytes`, `host`, `kept_by_copy`, `from_author` | Kim's own record of her node's work | Only what the node fetched by itself, ahead of time or to keep a copy. Media Kim opened, or watched through a viewing identity, is no event, since what she watched is never shown (§4). `host` names a person only when they're noted as a resharer hosting that file, by their own signed reshare (ADR 0025); otherwise it's left out, so "another node". `kept_by_copy`: a copy sent it, and the author's node couldn't be reached in that fetch or the last sync with them. `from_author` (2026-11-15, from the P6 gate run): the author's own node sent most of it. A fetch's files are summed into one event per post, so the node keeps who sent each file's bytes beside the event, in its own table and never in the event, and `from_author` is read from all of them (2026-12-04; before, one file from the author's node marked the whole post as hers). **"Most" means the largest contributor, not a majority:** the author's nodes, counted together as one source, sent at least as many bytes as any other single node. So with the author's nodes at 40% and two copies at 30% each, `from_author` is true though copies sent 60%. On a tie with another node, the author counts as the largest contributor; with no bytes from the author's nodes, it's false. `host`, when it isn't the author, is the copy that sent the most bytes, the lowest endpoint ID on a tie. It names no one the event didn't already, and tells only Kim that the author's node answered then, as her own sync with them does. |
| media served | `author`, `post`, `bytes` | Kim's own record | Which post, never to whom. |
| a machine met, or faded | `words`, `met` | as the machines table | Met when it starts answering, first or after fading; faded when it stops. Kept in memory, so a node off while one fades tells nothing. |

A test fails if an event holds a field not on this list, and the simulator checks that none holds any node's endpoint ID.

*Review (2026-11-14):* built from Kim's own counts: `posts_hosted` and `bytes_served` (everything served since each was reshared with hosting) and `people_found`. Copies served over a day or a week need a count the node doesn't keep yet. They come with ADR 0036's events (P6), as do the events themselves. Content isn't in the snapshot yet: a device reads a person's posts through `ProfileItems`, as their profile does. Also in the snapshot: `version`, a hash of the rest, so a device can ask `since` it; `level`; `more_people`, how many didn't fit.

### 4. What it never shows

- **Addresses:** IP addresses, direct endpoint IDs, relay URLs, onion addresses. Advanced shows the node's own endpoint IDs, as now; the Universe doesn't.
- **Where anyone is:** no location, guessed or otherwise, and no time zones.
- **What anyone watched,** Kim included: found posts opened through viewing identities stay unlinked to her ([ADR 0024](0024-watching-found-posts-without-your-identity.md)).
- **Scores:** the peer record's numbers per machine. Bands only, as above.
- **What was given on terms:** `PlaceWithin` answers. [ADR 0037](0037-how-are-we-connected.md) shows them as a gap of known length, never as the people in it.
- **A machine next to a person.** Kim's node knows a followed person's node keys, and separately the machine names it has met. The Universe draws people and machines in separate layers, with no line between them, and never tries to match them up. The one exception is Kim's own star, which is her node.
- **Requests' notes** (trust, replies), outside Activity.

### 5. Kim's own data stays hers

Whom Kim follows, the people she knows and her own counts (her followers' number among them) are hers to see on her phone. Her followers are follower nodes, not people: one is shown as a person only when her node already knows its owner through another tie ([ADR 0038](0038-likes-and-activity.md)). They aren't on this list's "never", but they are on the share card's ([ADR 0039](0039-sharing-your-universe.md)), which has its own, stricter allowlist.

## Options considered

- **The app reads the database** (through an export or SQL over the client protocol). Fastest to build, and no allowlist at all.
- **A request per table** (people, machines, peers). Each looks harmless, and the phone joins them. The allowlist is clearer in one place.
- **This: one snapshot, from one allowlist, with a test.**

## Consequences

- Each new thing the Universe shows needs a line in this record. That's deliberate.
- Screenshots of the Universe show only names that are public already. That doesn't apply to Kim's follows and the people she knows, who are drawn at step 1. The share card covers that case ([ADR 0039](0039-sharing-your-universe.md)), but an ordinary screenshot can't be stopped. The first run says so once: "the people near you here are the people you follow."

## Gate

A privacy review of every field, recorded in this ADR's table before P4 builds on it. Tests: the snapshot's schema matches the allowlist; a snapshot of a simulated world contains no endpoint ID, IP address or relay URL anywhere in its bytes; opening the Universe sends nothing new between nodes, apart from public material fetched through a viewing identity (counted in `osp-sim`).
