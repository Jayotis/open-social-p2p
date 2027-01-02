# ADR 0038: Likes, and one Activity inbox

**Status:** Accepted (2026-11-14), the maintainer's decision the day it was proposed. Step P8 of the Product Alpha ([ADR 0030](0030-product-alpha-before-testers.md)). Takes up M5's planned reactions. A new object in the native protocol ([ADR 0003](0003-native-social-protocol-v0.md)), sent the way replies are ([ADR 0028](0028-replies-let-in-by-the-creator.md)).

## Context

Kim posts and hears nothing back unless someone replies or reshares, and even then she has to look in several places. Most feedback on a social network is smaller than a reply.

## Decision

### 1. One reaction: Like

A **`Like { object }`** is signed by the person who likes, as AS2's `Like`. Only one kind, for now. Whether OSP ever has a dislike, or more reactions, is a later product decision.

- **Sending.** Jimmy's node sends it to the creator's node on the social endpoint, as it sends a reply, and tries again until it's answered (at most 7 days, not a reply's 30). One like per person per post; a second replaces the first.
- **Taking it back.** A signed `Undo` of the like, sent the same way.
- **Limits.** A like publishes nothing on the creator's behalf, so it needs no admission. The creator's node takes at most 60 likes an hour from one node, 2,000 new likes an hour in all, and keeps at most 100,000, dropping those on the oldest posts first.
- **Who sees what.** The creator's node shows Kim who liked her posts. Anyone reading a post's thread (`osp/replies/0`, through a viewing endpoint) sees how many people liked it, not who. The likes are signed, so a later version could show who.

### 2. What a like is not

A like doesn't count toward a node's standing, a voucher ([ADR 0029](0029-vouchers-within-six-steps.md)), hosting priority, or the order of any feed. Each of those would make likes worth faking. Changing that needs its own record.

### 3. Activity

One inbox, kept on the node, so each of Kim's phones sees the same thing read and unread:

- replies to her posts, and replies waiting for her ([ADR 0028](0028-replies-let-in-by-the-creator.md));
- likes, grouped ("Jimmy and 3 others liked your post");
- reshares of her posts (`Reshared`, [ADR 0029](0029-vouchers-within-six-steps.md));
- new followers. A follow is a node subscribing, and Kim's node keeps only that node's key, not whose it is. So Activity says "Someone new follows you" and names them only when her node can tie that follower node to an identity it already has: today, when the same node asked to be trusted ([ADR 0013](0013-trusted-followers.md)) and so sent its owner's profile. It never guesses from names or timing;
- "Jimmy says he knows you" (a trust request, which names him);
- her own replies published, as her node hears.

Each entry opens what it's about, and the words are those of a social app, not a log ([ADR 0031](0031-app-shell-home-universe-you.md)). A creator's node never tells a replier their reply was declined, and Activity doesn't either.

**Notifications.** On Android, the app checks its node in the background and notifies. iPhones need Apple's push service, which needs a server, and OSP has none. On an iPhone, Activity shows when the app is opened. Push for iPhones is left for later.

The same check warns her when her own node can't be reached, apart from Activity and from its notification ([ADR 0006](0006-desktop-first-always-on-node.md#amendment-2026-12-26-the-owner-is-warned-when-her-node-cant-be-reached), 2026-12-26).

*Built (2026-11-16, P8 part 4):* while the app isn't on screen, Android's scheduler has it ask the node for its unread count about every 15 minutes, and less often while the phone sleeps. Entries changed since the last notification are told in Activity's own words: one entry as its line, with what was said under it, or several as "3 new in Activity" with a line each. A second like on the same post takes a new place in Activity, so it's told too. There's one notification, updated in place, and it sounds once until it's seen, so a busy night doesn't wake anyone again and again. Android's Do Not Disturb and Bedtime mode silence it as they do any other. It goes once Activity is open, or when a later check finds nothing unread, as after reading on another device. Tapping it opens Activity. A check never makes a device key, and the phone asks once to show notifications (Android 13 and later), at pairing or on the first open of this version. Forgetting the node stops the checks. Tried on the Pixel 3 XL (Android 12) with node A: Kim's like came as "Kim liked your post “test video”" on the scheduler's own time, held back from sight under Do Not Disturb, and tapping it opened Activity and took it away. Tests: what's told, and that nothing is told twice.

*Built (2026-12-24, P12 stage 5.7):* a community has entries here too, each once: an offer to be a Writer; for its moderators, somebody suggested as one; Kim's first membership; that it isn't arriving any more; and that her leaving couldn't be delivered, or that fewer nodes confirmed it than hers asks for. Each opens where it's dealt with ([Doc 45](../45-p12-5-7-membership-interface.md#what-activity-tells-her)). The app asks for them while the Front Page is switched on. A node gives them only to an app that asks, and counts them apart, so an older app reads Activity as before. Corrected on 2027-01-01: when the app comes back to the screen with Activity open, it's read again, and its notification goes. Until then only pulling it down or opening it anew did that.

*Built (2027-01-01, P12 stage 6.6):* and who answered her in a community. There's one entry for each thing of hers that was answered, with how many people it was, and another for its reactions, so a crowd of new identities makes one line each. A switch on the community's page turns both off. Also somebody who asks her to sponsor a post, what came of her asking, and a post of hers that wasn't confirmed in its first day ([Doc 46](../46-p12-6-6-app-requirements.md#what-came-with-stage-57-2027-01-01)). New posts, and what others say to each other, are never announced.

## Options considered

- **Several reactions from the start.** More expressive, more to decide, and each one needs words in every language.
- **Likes as public lists**, as on Mastodon. Every like would become a public record of who reads whom. Counts are enough for the alpha.
- **Likes that count toward standing or ranking.** That's exactly what likes farms are for. Left out.

## Consequences

- One new object type. Nodes older than this version refuse it, which is fine: a like goes only to the creator's node.
- The thread endpoint carries a count per post.

## Gate

Kim posts, and sees likes, replies and reshares come in, in one place, without checking several screens. Tests: a like and its undo across Tor; the limits per node and in all; a like changes no standing, vouch or feed order; two phones agree on what's read.
