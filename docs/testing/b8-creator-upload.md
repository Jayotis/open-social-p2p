# B8: the creator's upload, with and without the follower swarm

**Status:** The swarm run passed both marks on 2026-10-24, and the other three runs were measured the same day ([results](#results)). The pass marks below were fixed that day, before anything was measured. Changing one later needs a dated note here saying what changed and why. Marks for repeating the strangers run once resharers keep track of copies were added on 2026-10-24, also before that run ([below](#strangers-once-resharers-keep-track-of-copies)), and the repeated run met all of them the same day. Marks for downloads in parts were added on 2026-10-24 too, before those runs ([below](#downloads-in-parts)), and both versions measured that day met them.

The [critical review](../reviews/2026-10-21-review-of-docs-12-and-13.md#b8-the-first-wave-still-hits-the-creator-serious) found that when someone posts, every follower's node fetches the media at once, so a home connection is swamped by the first wave (finding B8). The follower swarm ([doc 13](../13-hosting-roles-and-follower-swarm.md)) is meant to fix this: fetches are spread out, and early fetchers serve later ones. Doc 13 can't be accepted until this test shows that it works. The review requires the numbers to be written down first, so that results can't be read to fit afterwards.

## What happens today

- The creator's node serves at most 8 transfers at once. A request that finds no free slot within 10 seconds is refused as busy.
- A follower refused as busy asks the nodes it follows who else hosts the file. Only the creator has it, so the follower gives up. The media is fetched later, from the creator, when someone opens the post.
- Followers' prefetched copies are private, served only to their own phones.

Since the baseline was measured, a prefetch refused as busy is tried again later, waiting longer each time, and small files such as thumbnails have serving places of their own ([ADR 0003](../decisions/0003-native-social-protocol-v0.md)). Both apply whether or not the swarm is switched on.

So today a creator with 300 followers sends a few copies at once, and most followers don't get the media ahead of time. If every follower kept trying until it got the file, the creator would send all 300 copies: about 15.7 GB, which takes about **1.7 hours** at 20 Mbit/s.

## The harness

`osp-sim`, a new program in the workspace, used only for testing. It runs one creator and a few hundred followers as **real nodes in one process**: the same code as `osp daemon`, each with its own home directory, database and blob store, talking over loopback with relays off. A trial run on an ordinary desktop started 300 nodes in 38 seconds, using about 1 MB of memory each.

- **Upload speed.** Each node's upload is held to the speed of a home connection with the existing upload cap (`max_upload_mbps`). Downloads aren't limited, and loopback adds no delay or loss. Home connections are much faster down than up, so the upload is what runs out.
- **Followers already subscribed.** A node accepts at most 100 new followers an hour, a guard against floods. A creator with 300 followers gathered them over time, so the harness lifts that limit while it sets up. Settings like this one sit behind a build option (a Cargo feature) that only the harness turns on, so a real node can't use them.
- **What it measures**, all times counted from the moment of posting:
  - the bytes the creator sent, taken from its own peer record ([ADR 0011](../decisions/0011-measuring-peers.md)): "served to it", summed over all peers;
  - when each follower holds the whole verified file, found by checking each follower's feed once a second;
  - each follower's bytes sent, busy refusals and failed downloads, from the same records.
- **The video** is random noise, made with ffmpeg and posted through the creator's node like any other. Noise can't be compressed, so the node's encoder runs at its 1.5 Mbit/s ceiling and the size comes out as planned.
- **Output:** a summary for people to read, and optionally the full report as JSON. Copy the summary into [Results](#results) below.
- **In CI:** a small run (12 followers, 1 MB) as a test, so the harness keeps working. That's few enough that the creator's transfer limits never turn a follower away, which keeps the test steady. A second small run (12 followers, 2 MB, fetches spread over 10 seconds) has the swarm on, and two more add to it a quarter of the followers stopping, and 12 strangers after a reshare (with fetches spread over 30 seconds, so the first strangers hold a copy before the last ask who has one). The full runs below are started by hand: they take up to an hour and about 16 GB of disk, 26 GB with the strangers.

### Running it

Use a directory on a real disk: on many systems `/tmp` is held in memory. The directory must be empty or not exist yet, and is deleted afterwards (`--keep` keeps it).

```sh
cargo run --release -p osp-sim -- --dir /path/on/disk/b8-run \
  --label "$(git rev-parse --short HEAD)" --out b8-run.json
```

The defaults are the scenario below; `osp-sim --help` lists the options (followers, video size, upload speeds, time limit). Progress is logged every minute. Add `--swarm` for the swarm runs: followers then share what they prefetch, and spread their fetches of the video over up to 10 minutes, as a real node with `share_prefetched` on does (`--spread-secs` changes that). For the other runs below:

- **Fewer followers:** `--followers 100`.
- **Followers dropping out:** `--drop-out 60` stops 60 followers, the last of each group of five, so every upload speed loses some. By default they stop 8 minutes after posting (`--drop-out-secs`), when about 40% of followers held the video in the swarm run and the creator had sent all it would. The times count only the followers that stayed.
- **Strangers after a reshare:** `--strangers 200` adds 200 nodes that follow only the first follower. It reshares the post, hosting its media, as soon as it holds the video. The summary gives the strangers' times, from posting and from the reshare, what the resharer sent, how many copies the creator sent strangers, and the strangers' [marks](#strangers-once-resharers-keep-track-of-copies).
- **Several posts:** `--posts 5` has the creator post 5 videos, each once the last has spread (or `--minutes` passed for it), with followers alone. For each post after the first, the summary gives the creator's copies, the times, and the share of what followers got from other followers that came from one they had worked with on an earlier post; then how many pairs of followers worked together, one way and both. Followers try their partners first ([ADR 0023](../decisions/0023-followers-keep-working-together.md)); `--no-partners` turns that off, for the rules before.
- **Latecomers:** `--latecomers 10` adds 10 nodes that follow the creator once the run is over, one after another. Each fetches the video at once, without spreading its fetch out, and the summary gives how long half of them and all of them took, from following to holding it, and what the creator sent them. Nothing else in the summary counts them. `--sources 1` makes every node fetch from one node at a time, as before downloads in parts.

What loopback can't show: delay, packet loss, slow downloads and connections dropping out, NAT and relays. `--net` runs the nodes over a simulated network of home connections instead, with all of these but NAT and relays; its runs and marks have [their own plan](network-conditions.md).

## The scenario

- One creator, **300 followers**, all online and subscribed.
- The creator posts one **52 MB video**: the size of a 5½-minute clip at the v1-720p profile ([ADR 0005](../decisions/0005-media-profile-v1.md)).
- **Upload speeds:** the creator 20 Mbit/s. Followers, a third each at 5, 10 and 20 Mbit/s.
- Each run ends when every follower has the file, or one hour after posting.

## Pass marks

The follower swarm passes B8 when, in the scenario above, **both** hold:

1. **The creator's upload falls substantially:** it sends at most **30 copies** (1.57 GB) in total, a tenth of the 300 it would send alone. At 20 Mbit/s it could send about 43 copies in the first 15 minutes, so most of the copies have to come from the swarm.
2. **Followers still get the media promptly:** 95% of followers hold the verified file within **15 minutes** of posting, and every follower within **30 minutes**. Doc 13 suggests spreading fetches over 0 to 10 minutes; that's a starting point and can change, but these two times can't.

Recorded too, without a pass mark:

- the time until 50%, 95% and 100% of followers hold the file;
- the creator's upload over time, minute by minute;
- what each follower sent: most, median, and how many sent nothing;
- busy refusals and failed downloads.

### Strangers, once resharers keep track of copies

Fixed on 2026-10-24, before the run was repeated. The first strangers run (below) was only compared with the marks. Once a resharer that hosts keeps track of which of its followers hold a copy ([doc 13](../13-hosting-roles-and-follower-swarm.md#strangers-arriving-from-outside) phase 2), the strangers run is repeated and judged. It passes when **all** of these hold:

1. **The creator's upload stays low:** it sends at most **50 copies** in total. That is the same rule as above, a tenth of the nodes that get the video, now 300 followers and 200 strangers. The first strangers run sent 160.
2. **Strangers get the media promptly:** 95% of strangers hold the verified file within **15 minutes of the reshare**, and every stranger within **30 minutes of it**. Strangers can't start before the reshare exists, so their clock starts then.
3. **Followers still meet their marks:** 95% within 15 minutes of posting and all within 30.

### Downloads in parts

Fixed on 2026-10-24, before measuring. With [doc 13](../13-hosting-roles-and-follower-swarm.md#how-a-post-spreads) phase 2's downloads in parts, a node fetches a large file from up to three of the followers named as holding a copy at once, each sending a part of it, and asks the creator's node only for what they couldn't send. The swarm run is repeated twice on the same code, the same day: once as a real node does it (**in parts**), and once fetching from one node at a time (`--sources 1`, **one at a time**), as before. Both runs add 10 **latecomers** (`--latecomers 10`): once the run is over, they follow the creator one after another, and each fetches the video at once, with nothing else going on. How long each takes, from following to holding the video, shows how fast one download from the swarm is; in the run itself, the spread of up to 10 minutes would hide it.

Downloads in parts pass when **all** of these hold:

1. **The swarm's marks still hold** in the run in parts: the creator sends at most 30 copies, 95% of followers hold the video within 15 minutes, and all within 30.
2. **A download is at least twice as fast:** half of the latecomers hold the video within half the time it takes half of them one at a time.
3. **The creator is still spared:** in the run in parts, it sends the latecomers at most 0.1 copies between them, which leaves room for their thumbnails only.

The first version met these marks but slowed the spread while hosts were busy, which no mark covered. After a change, both runs were repeated on the new code the same day, with the marks unchanged ([results](#results)).

### Several posts, partners first

Fixed on 2026-11-29, before measuring: [ADR 0023](../decisions/0023-followers-keep-working-together.md)'s step 2 gate. Followers try first the followers they swapped the creator's media with. The scenario is the swarm on the simulated network (`--swarm --net`), with **100 followers and a 20 MB video** (300 followers and 52 MB over 5 posts would need about 78 GB of disk), and **5 posts**, each once the last has spread (`--posts 5`). It runs twice on the same code, the same day, with the same seed: once with partners first, and once without (`--no-partners`), as before.

Partners first passes when **all** of these hold, in its run:

1. **B8's marks hold for every post:** the creator sends at most 10 copies (a tenth of the followers), 95% of followers hold it within 15 minutes, and all within 30.
2. **Pairs work together again:** for each of posts 3 to 5, the share of what followers got from other followers that came from one they had worked with on an earlier post is higher than without partners. And as many pairs or more worked together both ways by the end.
3. **Nobody is left out:** for each post, the followers that served any of it are at least 90% as many as without partners. The places for nodes not worked with are what keep that.

Not covered: followers arriving between posts, ADR 0023's "newcomers serving their first copy no later than before". Every follower here starts with the first post, so mark 3 stands in for it.

## Runs

| Run | Code | What it shows |
| --- | --- | --- |
| **Baseline** | today's `main` | where things start: how many followers get the file in the hour, and what the creator sends |
| **Swarm** | swarm basics, switched on | **the pass marks are judged on this run** |
| Fewer followers | swarm, 100 followers | whether the creator's upload grows with the number of followers |
| Followers dropping out | swarm, a fifth of the followers stop partway through | whether the spread recovers when sources disappear |
| Strangers after a reshare | swarm, plus 200 nodes that don't follow the creator fetching the post through a reshare | the cost of `WhoHosts` pointing strangers only at the creator and resharers (doc 13) |
| Strangers, resharers' swarms | the same, with doc 13 phase 2 | whether strangers that follow a resharer can get the video from each other; judged on the [marks above](#strangers-once-resharers-keep-track-of-copies) |
| Swarm, in parts | swarm, downloads in parts (doc 13 phase 2), 10 latecomers | whether fetching from several followers at once keeps the swarm's marks and speeds up a download; judged on the [marks above](#downloads-in-parts), with the next run |
| Swarm, one at a time | the same code, fetching from one node at a time, 10 latecomers | what the latecomers take without parts |

Only the swarm run, the second strangers run and the two runs with latecomers are judged. The others are compared with the same marks, and reported either way.

## Results

| Date | Run | Code | Followers holding the video | 50% / 95% / all | Creator sent | Pass marks |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-10-24 | Baseline | `e61641f` | 8 of 300 after an hour | not reached | 8 copies (418 MB), all in the first 3 minutes; 1,130 requests refused as busy | creator met; 95% and all missed |
| 2026-10-24 | **Swarm** | `9d9c982` | 300 of 300 after 14 minutes | 509 s / 671 s / 843 s | 20.2 copies (1,055 MB), all in the first 8 minutes; 117 requests refused as busy | **all met** |
| 2026-10-24 | Fewer followers | `d1c4662` | 100 of 100 after 12 minutes | 417 s / 668 s / 708 s | 9.1 copies (473 MB), all in the first 4 minutes; 8 requests refused as busy | all met (the creator's mark is a tenth of the followers: 10 copies) |
| 2026-10-24 | Followers dropping out | `d1c4662` | 240 of the 240 that stayed, after 13 minutes | 462 s / 642 s / 761 s | 17.2 copies (897 MB), all in the first 7 minutes; 118 requests refused as busy | all met |
| 2026-10-24 | Strangers after a reshare | `d1c4662` | followers: 300 of 300 after 15 minutes; strangers: 152 of 200 after an hour | followers: 562 s / 742 s / 900 s; strangers: 2,624 s / not reached / not reached | 160.4 copies (8,367 MB): 24.2 to followers, 136.2 to strangers, still sending when the hour ended; 1,101 requests refused as busy | followers' times met; creator missed (what it sent followers alone would meet it); strangers missed both times |
| 2026-10-24 | **Strangers, resharers' swarms** | `2fd6be4` | followers: 300 of 300 after 13 minutes; strangers: 200 of 200, 12 minutes after the reshare | followers: 470 s / 692 s / 755 s; strangers, from the reshare: 395 s / 646 s / 734 s | 32.2 copies (1,681 MB): 20.2 to followers, 12.0 to strangers, none after 16 minutes; 196 requests refused as busy | **all met** |
| 2026-10-24 | Swarm, in parts, first version | `1641a35` | 300 of 300 after 15 minutes; latecomers: half within 14.8 s, all within 22.7 s | 591 s / 701 s / 867 s | 24.4 copies (1,272 MB), all in the first 11 minutes; 343 requests refused as busy; latecomers 0.01 | all met, but the spread slowed (below) |
| 2026-10-24 | Swarm, one at a time | `1641a35` | 300 of 300 after 13 minutes; latecomers: half within 42.0 s, all within 83.8 s | 491 s / 676 s / 750 s | 21.2 copies (1,107 MB), all in the first 9 minutes; 175 requests refused as busy; latecomers 0.01 | the comparison for the run above |
| 2026-10-24 | **Swarm, in parts** | `5890a80` | 300 of 300 after 12 minutes; latecomers: half within 14.1 s, all within 23.6 s | 471 s / 610 s / 675 s | 18.2 copies (951 MB), all in the first 8 minutes; 161 requests refused as busy; latecomers 0.01 | **all met** |
| 2026-10-24 | Swarm, one at a time | `5890a80` | 300 of 300 after 13 minutes; latecomers: half within 42.1 s, all within 84.0 s | 487 s / 687 s / 772 s | 20.2 copies (1,054 MB), all in the first 8 minutes; 166 requests refused as busy; latecomers 0.01 | the comparison for the run above |
| 2026-11-29 | Several posts, partners first, first version | `1acbedf` | 100 of 100, every post | post 1: 328 s / 588 s / 598 s | post 1: 4.2 copies; posts 2–5: 1.2 to 8.2 | mark 3 missed on post 5 (below) |
| 2026-11-29 | Several posts, without partners | `1acbedf` | 100 of 100, every post | post 1: 331 s / 583 s / 608 s | post 1: 2.2 copies; posts 2–5: 1.2 to 11.2 | the comparison for the run above |
| 2026-11-29 | Several posts, partners first | `574b0f7` | 100 of 100, every post | post 1: 347 s / 584 s / 607 s | post 1: 10.2 copies; posts 2–5: 2.2 to 6.5 | mark 1 missed on post 1, by 0.2 copies (below) |
| 2026-11-29 | **Several posts, partners first, again** | `574b0f7` | 100 of 100, every post | post 1: 341 s / 573 s / 607 s | post 1: 3.2 copies; posts 2–5: 2.8 to 6.2 | **all met** |
| 2026-11-29 | Several posts, without partners | `574b0f7` | 100 of 100, every post | post 1: 304 s / 583 s / 594 s | post 1: 4.2 copies; posts 2–5: 3.2 to 8.7 | the comparison for the two runs above |

**Baseline.** 300 followers subscribed in 5 seconds; the video came out at 52.2 MB.

- The 8 followers that got one of the creator's 8 transfer places shared its 20 Mbit/s and had the video at 171 s.
- Every other follower was refused as busy, asked who else hosts the video, was refused again, and gave up. Nothing tried again during the hour, so the creator's upload sat idle for the remaining 57 minutes while 292 followers didn't have the video.
- 274 followers didn't get the thumbnail either: all 8 places were taken by videos, so the thumbnails, 37 KB each, were refused too.
- Followers sent nothing, since their prefetched copies are private.
- The creator's pass mark is met only because almost nothing was delivered. That's why the swarm run has to meet both marks.

**Swarm.** The same scenario with `--swarm`: followers share what they prefetch, and each waited a random 0 to 10 minutes before fetching the video.

- The creator sent 20 copies of the video, and the thumbnail to every follower: 20.2 copies of the media, two thirds of what the mark allows. The followers sent the other 280 copies between them.
- The first followers held the video at 161 s. The creator's copies rose from 8 at 3 minutes to 20 at 8 minutes, then stayed at 20 while the rest of the followers fetched from each other.
- Half the followers held it at 8½ minutes, 95% at 11 minutes, and all 300 at 14 minutes. The spread of up to 10 minutes accounts for most of that.
- 119 followers sent something; the busiest sent 11 copies, and 181 sent nothing. Followers at 5, 10 and 20 Mbit/s sent 99, 76 and 105 copies: slow followers served about as much as fast ones, each copy just taking longer.
- Followers' downloads: 600 completed, 515 refused as busy, none failed or sent bad data. Each busy refusal cost the requester up to 10 seconds of waiting before it moved on to the next host. That cost was paid without missing a mark here, but it is the first thing to look at if a later run is slow.
- Loopback adds no delay or loss, every follower stayed online, and none were strangers. The runs below test followers stopping and strangers; delay and loss wait for the slow and flaky network harness.

**Fewer followers.** The swarm run with 100 followers. Run with `main` at `d1c4662`, whose node code is the same as `9d9c982`'s: only the harness changed.

- The creator sent 9.1 copies, all in the first 4 minutes: 8 to the followers that took its 8 transfer places first, then one more. Followers sent the other 91 between them; the busiest sent 6, and 53 sent nothing.
- With a third of the followers, the creator sent about half as many copies: 9 here, 20 for 300 followers. Its first copies go to whoever fetches first, before any follower holds one, so its share of the copies falls as the audience grows: 9% here, 7% for 300.
- 95% of followers held the video at 11 minutes and all at 12. Only 19 downloads were refused as busy, against 515 for 300 followers.

**Followers dropping out.** The swarm run with 60 followers, the last of each group of five, stopping 8 minutes after posting. By then 163 followers held the video, 32 of them among those stopping. The times count the 240 that stayed.

- The creator had sent its 17.2 copies by 7 minutes, before anyone stopped, and sent nothing after. The 240 that stayed got the rest from each other, and as promptly as in the swarm run: 95% at 642 s and all at 761 s.
- Losing sources cost little. 9 downloads failed when their source stopped partway, and 7 times a follower couldn't connect to a follower that had stopped but was still named as holding a copy, costing a 10-second connect timeout each time. The two slowest followers finished about 70 seconds after the rest.
- The log has one error per stopped follower, from the blob store's clean-up: it runs every 10 minutes and outlives a node that stops, so it fails once and ends. A real node's process ends when it stops, so this shows only when nodes stop inside a process that keeps running, as here.

**Strangers after a reshare.** The swarm run plus 200 nodes that follow only the first follower, which uploads at 5 Mbit/s and reshared the post with hosting at 574 s, once it held the video.

- Followers were hardly affected: all 300 held the video at 15 minutes, against 14 without strangers, and the creator sent them 24.2 copies.
- Strangers were slow: half held the video after 44 minutes, and 152 of 200 after an hour. They had two sources. The resharer sent 31 copies, as many as its upload allowed. The creator sent 136, and once the followers were done its 4 places for strangers took its whole upload, about 3 copies a minute until the hour ended.
- Strangers sent each other nothing, though they share what they prefetch. Nobody names a stranger with a copy to another stranger: the creator's node names to strangers only hosts that are public by choice, and the resharer's node doesn't keep track of which of its followers hold a reshared post's media. Strangers also fetch a reshared post's media at once instead of spreading their fetches out, so all 200 asked together: 2,925 of their requests were refused as busy.
- 13 strangers gave up prefetching the video: 5 after being refused as busy too many times, and 8 after a download took longer than the 10 minutes a download may take. The resharer's 5 Mbit/s shared by 8 transfers gives each about 0.6 Mbit/s, at which a 52 MB copy takes about 11 minutes. That is also below the video's 1.5 Mbit/s, so a node with a slow upload should perhaps offer fewer places at once.
- This is the cost [doc 13](../13-hosting-roles-and-follower-swarm.md#strangers-arriving-from-outside) expected of naming followers only to followers, now measured. Its proposed next step is that a resharer that hosts keeps track of its own followers' copies, as the creator's node does; this run would then be repeated with pass marks fixed first.

**Strangers, resharers' swarms.** The strangers run again with doc 13 phase 2, judged on the [marks fixed for it](#strangers-once-resharers-keep-track-of-copies). The resharer's node keeps track of which of its followers hold a copy and names a few to its other followers. Strangers spread their fetches out, ask it who has a copy, try the followers it names first and the creator's node last, and tell it when they hold a copy. The same code gives a node with an upload cap one transfer place per 1.5 Mbit/s, between 2 and 8: in the first strangers run, the resharer's 5 Mbit/s shared by 8 transfers was too slow to finish a copy within the 10-minute download limit. This run measures the two changes together. The resharer, uploading at 5 Mbit/s, reshared at 671 s, once it held the video.

- Every stranger held the video 12 minutes after the reshare, and 95% at 11 minutes, against 152 of 200 after an hour in the first strangers run. As for followers, the spread of up to 10 minutes accounts for most of that.
- The creator sent 32.2 copies in all, against 160 before: 20.2 to followers and 12 to strangers. The 12 went out between 2 and 5 minutes after the reshare, before strangers held copies of their own, and the creator sent nothing after that.
- Strangers sent each other 185 copies: 98 of them sent something, the busiest 9. The resharer sent 3.1 copies, against 31 before. With its followers naming each other, it's mostly a source of names rather than of copies.
- Busy refusals fell: 214 for strangers' downloads, against 2,925, and 196 at the creator, against 1,101. No download failed and no stranger gave up, against 35 failed downloads and 13 strangers giving up before.
- Followers met their marks as in the swarm run (95% at 692 s, all at 755 s), and the creator sent them 20.2 copies, the same as then. Their downloads were refused as busy 687 times, against 515 in the swarm run: followers with a slow upload now offer fewer places at once.
- The swarm run itself hasn't been repeated with the fewer places; this run's followers are the nearest measure.

**Downloads in parts.** The swarm run with downloads in parts, judged on the [marks fixed for it](#downloads-in-parts), each time beside a run of the same code fetching from one node at a time, measured the same day. In each, 10 latecomers then followed the creator one after another. The one-at-a-time runs are also the swarm run repeated with the fewer places: the creator sent 21.2 and 20.2 copies, against 20.2 in the first swarm run, and all followers held the video at 750 s and 772 s, against 843 s.

- The first version (`1641a35`) met every mark. Half the latecomers held the video within 14.8 s, against 42.0 s one at a time: a download was 2.8 times as fast. The creator sent latecomers 0.01 copies, their thumbnails. But while hosts were busy, the spread slowed: half the followers held the video at 591 s, against 491 s one at a time; the creator sent 24.4 copies, against 21.2; and followers' downloads were refused as busy 2,428 times, against 650. A node that finished its part and took over half of another, or picked up a part a busy node had refused, asked its host again and waited behind everyone else. When it was refused, the part was left to a node not asked yet, or in the end to the creator.
- In the second version (`5890a80`), a host keeps a node's places for 2 seconds after a transfer of part of a file, for that node's next request for the same file, and a part a node couldn't send waits for a node that has sent its own. It met every mark again. The spread was the fastest of any swarm run: half the followers held the video at 471 s, 95% at 610 s and all at 675 s, against 487 s, 687 s and 772 s one at a time. The creator sent 18.2 copies, against 20.2, the fewest of any swarm run.
- Latecomers: half held the video within 14.1 s and all within 23.6 s, against 42.1 s and 84.0 s one at a time, three times as fast. One at a time, a latecomer's time depends on the one host it draws: 52 MB takes about 21 s at 20 Mbit/s and 83 s at 5 Mbit/s. In parts, three hosts send at once, and a fast one takes over from a slow one.
- More, smaller transfers: followers completed 1,541 downloads, against 600, since a copy now comes in three parts or more, and 75 followers sent nothing, against 167. Busy refusals were 861, against 669 one at a time: each node now asks three hosts at once, so more requests meet a full host. A refused part waits for one of the others, so this costs little time.
- Still loopback: no delay, loss or slow peers, and every follower stayed online. The slow and flaky network harness, a later M3 item, is where the parts' handling of slow and vanishing hosts gets a harder test.

**Several posts, partners first.** Judged on the [marks fixed for it](#several-posts-partners-first). Five runs on 2026-11-29, each of 100 followers and 5 posts of a 20 MB video on the simulated network.

- The first version (`1acbedf`) gave partners 2 of a download's 3 places. Pairs worked together again far more: 39% to 46% of what followers got from followers came from a partner, against 9% to 17% without, and 108 pairs worked together both ways, against 62. But on post 5 only 68 followers served any of it, against 78 without: under the 70 that mark 3 asks. Partners took the places that nodes not worked with would have had.
- The second version (`574b0f7`) gives partners one place in three and leaves two to nodes not worked with. Its first run missed mark 1 on post 1: the creator sent 10.2 copies, against at most 10. Post 1 comes before any follower has partners, and the run without partners on the same code sent 4.2; every later post of that run met all three marks. The maintainer chose to run partners first again, unchanged.
- The rerun met every mark. Per post, against the run without partners:

| Post | Creator sent | 95% / all held it | From a partner | Followers that served it |
| --- | --- | --- | --- | --- |
| 1 | 3.2 / 4.2 copies | 573 s / 607 s, against 583 s / 594 s | none yet | 100 / 100 |
| 2 | 5.2 / 8.7 | 559 s / 596 s, against 597 s / 609 s | 25% / 7% | 74 / 76 |
| 3 | 2.8 / 3.2 | 579 s / 606 s, against 586 s / 608 s | 27% / 12% | 72 / 72 |
| 4 | 3.2 / 4.2 | 580 s / 604 s, against 561 s / 588 s | 29% / 12% | 72 / 77 |
| 5 | 6.2 / 4.2 | 568 s / 592 s, against 580 s / 606 s | 35% / 15% | 79 / 76 |

- Pairs that worked together both ways: 65, against 58 without. With one place in three, the share from partners still grows with each post, but more slowly than in the first version.
- The creator's copies vary a lot from run to run: post 1 sent 3.2 and 10.2 copies in two runs of the same code, and 11.2 on post 3 of the first run without partners. A single run near the mark of 10 says little either way. Every follower starts with the first post here, so newcomers between posts are still untested (see the marks).
