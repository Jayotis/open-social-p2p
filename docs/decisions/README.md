# Architecture Decision Records

Each record captures one significant decision: the problem, the options considered, what was chosen and why, and when to revisit it. The format follows the template in [Contributing and open decisions](../07-contributing-and-open-decisions.md#architecture-decision-record-template).

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-home-node-architecture.md) | Home node architecture: phone as a thin client | Accepted; hosted-node plan superseded by 0006 |
| [0002](0002-rust-and-iroh.md) | Rust core on iroh and iroh-blobs | Accepted |
| [0003](0003-native-social-protocol-v0.md) | Native node-to-node social protocol (v0) | Accepted |
| [0004](0004-signed-objects-and-ids.md) | Signed objects and content identifiers | Accepted; who signs objects changed by 0010 |
| [0005](0005-media-profile-v1.md) | Media profile v1: 720p, low bitrate, metadata stripped | Accepted |
| [0006](0006-desktop-first-always-on-node.md) | Desktop-first, always-on personal node | Accepted |
| [0007](0007-transport-privacy-defaults.md) | Transport privacy defaults: private messages, direct media | Accepted; phases 2 and 3 decided by 0014 |
| [0008](0008-device-pairing-and-client-protocol.md) | Device pairing and the client protocol | Accepted |
| [0009](0009-identity-backup-and-recovery.md) | Identity backup and recovery | Accepted |
| [0010](0010-signing-keys-and-revocation.md) | Signing keys, and taking a stolen one back | Accepted |
| [0011](0011-measuring-peers.md) | Measuring peers | Accepted |
| [0012](0012-sharing-prefetched-copies.md) | Sharing prefetched copies is asked at setup | Accepted |
| [0013](0013-trusted-followers.md) | Trusted followers, asked for and allowed on the phone | Accepted |
| [0014](0014-finding-people-and-private-messages.md) | Finding people and content, with messages between nodes over Tor | Accepted; how directories are used and step 4 changed by 0015, and who may connect directly by 0018 once built |
| [0015](0015-nodes-meet-first.md) | Nodes meet first: machine names, and what they may say | Accepted; detail added and limits changed by 0016 to 0018; `Known` changed by 0022 |
| [0016](0016-machine-acquaintances.md) | Machine acquaintances, reciprocity and referrals | Accepted 2026-11-08; stages A, A2 and A3 built, A2's gate missed and merged all the same, A3's missed and merged with introductions off by default; introductions and references replaced by 0022; where a machine introduced counts, and who may introduce, changed by 0021 |
| [0017](0017-one-hop-forwarding.md) | Two hops for pairs without a direct link | Accepted 2026-11-08; not built; built in P11 since 0043; carrying on by default for every node since 2026-11-20 |
| [0018](0018-earned-direct-connections.md) | Earned direct connections | Accepted 2026-11-08; not built |
| [0019](0019-taking-posts-and-media-down.md) | Taking posts and media down | Accepted |
| [0020](0020-sharing-media-you-open.md) | Sharing media you open, with peers that worked for you | Superseded by 0025 (2026-11-09) before it was built |
| [0021](0021-introduced-machines-count-among-those-who-greet.md) | A machine introduced counts among those who greet | Accepted 2026-11-08; built with 0016's stage A3, whose gate was missed; introductions off by default; replaced by 0022 |
| [0022](0022-lists-and-introductions-are-earned.md) | Lists and introductions are earned | Accepted 2026-11-08; changes 0015's `Known`, makes 0016's introductions and references one feature, replaces 0021; built after carrying |
| [0023](0023-followers-keep-working-together.md) | Followers keep working together | Proposed 2026-11-08; revised 2026-11-29 for P12 to partners first only, kept per swarm and per direction; middle turns overtaken by 0043's probation; marks 4 and 6 missed in 0017's stage A model |
| [0024](0024-watching-found-posts-without-your-identity.md) | Watching a found post without showing who you are | Accepted 2026-11-09; not built; settles 0015's open question on found posts' media |
| [0025](0025-shared-posts-are-found-and-hosted.md) | Shared posts are found, and hosted for whoever finds them | Accepted 2026-11-09; not built; builds on 0024; adds to 0015's directories and doc 13's resharers' swarms; supersedes 0020 |
| [0026](0026-help-distribute.md) | Help Distribute: hosting public media without a reshare | Proposed 2026-11-09, approved in principle, revised after review; 2026-11-29: a retired hosting key is refused for 90 days, settling the open issue, and holds take a community kind for P12; a hosting identity bound to nothing, fetching through viewing endpoints; holds in place of one class per file; revisits part of 0016; after the 0024/0025 milestone |
| [0027](0027-directory-bootstrap-list-and-mirror.md) | A signed list of directories, and a mirror of their listings | Proposed 2026-11-09, approved in principle, revised after review; built after the invited alpha; snapshots in pages, from measured sizes; adds to 0015's directories and 0014's step 6 |
| [0028](0028-replies-let-in-by-the-creator.md) | Replies, let in by the creator's node | Accepted 2026-11-12: the creator's circle gets in directly, others go to requests; automatic admission by level left to a later record |
| [0029](0029-vouchers-within-six-steps.md) | Vouchers within six steps of the creator | Accepted 2026-11-12: a replier carries who vouched for them, up to 3 steps back; the creator's node and circle place up to 3 steps out; the reply is published when they meet at enough points on separate chains for the distance. Amended 2026-11-13 after its simulation: separate chains, a table of 3, 4 and 6 points, 150 ms of work. On by default since it passed. Amended 2026-11-27: a vouch is its own signed object, issued 10 minutes after a reshare, valid 30 days and renewed unless blocked (not built yet) |
| [0030](0030-product-alpha-before-testers.md) | A Product Alpha before testers | Accepted 2026-11-14; replaces M5 and the invited mechanism alpha as the next gate; sets the order P1 to P16 (amended 2026-11-28) |
| [0031](0031-app-shell-home-universe-you.md) | App shell: Home, Universe and You; staged Front Page and Media | Accepted 2026-11-14; P1; revised 2026-11-29 for agreed P12/P13 five-place direction, not yet implemented |
| [0032](0032-profiles-people-want-to-follow.md) | Profiles people want to follow | Accepted 2026-11-14; P2; adds a picture and links to `Person`, and editing on the phone |
| [0033](0033-what-the-universe-may-show.md) | What the Universe may show | Accepted 2026-11-14; P3; one allowlist for everything the map draws |
| [0034](0034-a-universe-in-levels.md) | A Universe in levels | Accepted 2026-11-14; P4; a recursive tree on the node from public evidence only, unplaced people as a background field, stable places, bounded snapshots |
| [0035](0035-exploring-the-universe.md) | Exploring the Universe | Accepted 2026-11-14; P5; replaces M5's Explore lanes; search on the map |
| [0036](0036-showing-what-the-network-does.md) | Showing what the network does | Accepted 2026-11-14; P6; real events only; your node's summary |
| [0037](0037-how-are-we-connected.md) | How are we connected? | Accepted 2026-11-14; P7; shows ADR 0029's separate chains |
| [0038](0038-likes-and-activity.md) | Likes, and one Activity inbox | Accepted 2026-11-14; P8; a signed `Like` with no part in standing or ranking |
| [0039](0039-sharing-your-universe.md) | Sharing your Universe | Accepted 2026-11-14; P10; a share card from its own, stricter allowlist |
| [0040](0040-the-night-sky-look.md) | The night sky look | Accepted 2026-11-16; P9; night first, Inter, icons with counts on posts, pictures of the look in tests |
| [0041](0041-public-communities-and-stewards.md) | Organic public communities and collective governance | Accepted 2026-11-29; P12 umbrella, revised from the 2026-11-16 single-owner proposal; built in the order of [doc 42](../42-p12-build-plan.md) |
| [0042](0042-content-rules-reports-and-the-project-hide-list.md) | Content rules, reports and the project's hide list | Accepted 2026-11-17; P11, before outside testers; answers 0019's open question on the first list |
| [0043](0043-the-media-plane-before-the-alpha.md) | OSP's own media plane, built before the alpha | Accepted 2026-11-18; P11; amends 0017 (seed carriers, built now) and 0030 §3; amended 2026-11-20 (every node carries from the middle, relay fallback order); [design note](0043-design-note-carrier-circuits.md) accepted |
| [0044](0044-project-relays-for-the-alpha.md) | Project relays as bootstrap and fallback while carrying is built | Accepted 2026-11-19; P11; amends 0043 without changing its timing |
| [0045](0045-community-records-and-sync.md) | Community records, store and sync | Accepted 2026-11-30; P12 stage 2 spec ([doc 42](../42-p12-build-plan.md)); one `Community` payload, pending table, `osp/community/0`, test clock, test-only communities |
| [0046](0046-community-tags-and-emerging-groups.md) | `@-` tags and emerging groups | Accepted 2026-12-01; P12 stage 3 spec ([doc 42](../42-p12-build-plan.md)); tag grammar and index, reshare evidence, seed expansion, Discover list |
| [0047](0047-community-subscriptions-and-hosting.md) | Community subscriptions and hosting | Accepted 2026-12-02; P12 stage 4 spec ([doc 42](../42-p12-build-plan.md)); subscriptions and the participation declaration, community peers and partners, community holds, one budget. Amended 2026-12-10 to ordinary distribution (scarcity first moved out of stage 4), and several times since; its own [guide](0047-community-subscriptions-and-hosting.md#how-to-read-this-record) says which parts hold. Stage 4 as built: [doc 43](../43-p12-community-distribution-as-built.md) |
| [0048](0048-community-standing-and-sponsorship.md) | Community standing and sponsorship | Accepted 2026-12-04; P12 stage 5 spec ([doc 42](../42-p12-build-plan.md)); community work days, membership vouchers with issuer basis, derived standing, Writer recognition, sponsorship |
| [0049](0049-community-threads-and-replies.md) | Community threads and nested replies | Accepted 2026-12-16, after the maintainer's review and their decisions on its six choices; not yet built; P12 stage 6 spec ([doc 42](../42-p12-build-plan.md)); stage 6 adds nothing essential, content beside small signed records, a horizon for replies, room shared with files, limits on intake, emoji at once and text after one voucher (Doc 36's decision 35 amended), sync for discussion without new epochs on removal, deletes; placements with receipts, replies, withdrawal and closing |
| [0050](0050-governance-revisions-and-certification.md) | Governance revisions and certification | Accepted 2026-12-04; P12 stage 7 spec ([doc 42](../42-p12-build-plan.md)); revisions and named approvals, Malachite certification, rosters from membership evidence, moderator promotion. Amended 2026-12-24: accepting an office is consent to have one's profile passed on in the community while it's held |
| [0051](0051-scarcity-investigate-copy-release.md) | Scarcity: what to investigate, what to copy, what to let go | Accepted for exploration 2026-12-08; P12 4.6; to amend 0047 §4.4 once a variant is chosen: claims put off a copy (24 online hours, safeguarded) but never count as copies or decide eligibility, fetches only from known holders, confirmations discounted while their peer is out of reach; release unchanged; variants compared in small runs |
| [0052](0052-rounds-dont-read-history.md) | A round with nothing new doesn't read a community's history | Accepted 2026-12-19; the work of a round is bounded by what changed since the last, never by the records, vouchers or files a community has accumulated; totals kept as rows change, never cached decisions; enforced by a test in CI that counts the database's work at two sizes of history |

Proposals under review that may become ADRs: [peer reciprocity and recognition](../12-peer-reciprocity-and-recognition.md) (its first phase, measuring, is ADR 0011) and [hosting roles and the follower swarm](../13-hosting-roles-and-follower-swarm.md) (its first phase is accepted, and whether to share copies is asked at setup, ADR 0012). See the [critical review](../reviews/2026-10-21-review-of-docs-12-and-13.md) for what blocks them.

A record marked *Accepted* can still be superseded. Write a new ADR that links back to it rather than rewriting history.

A [review of ADRs 0016 to 0019](../reviews/2026-11-04-review-of-adrs-0016-to-0019.md) checked their drafts against the code and outside sources, and they were revised after it. It changes no ADR's status.
