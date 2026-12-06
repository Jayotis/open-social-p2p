# ADR 0048: Community standing and sponsorship

**Status:** Accepted (2026-12-04). Choices 1, 2, 3, 4, 6, 8 and 9 decided by the maintainer with additions, 5, 7 and 10 taken as leaned, and three corrections made ([Choices](#choices-for-the-maintainer), [the review](#the-maintainers-review-2026-12-04)). Amended the same day: leaving recognized membership is public ([the amendment](#amendment-leaving-membership-is-public-2026-12-04)). The spec for stage 5 of the [P12 build plan](../42-p12-build-plan.md#stage-5--standing-and-sponsorship-docs-24-35-adr-0048). It carries out [Doc 24](../24-p12-4-layered-standing-and-sponsorship.md)'s parts A–D and F and decisions 21–30 of [Doc 35](../35-p12-technical-standing-and-sponsorship.md), on [ADR 0045](0045-community-records-and-sync.md)'s records and sync and [ADR 0047](0047-community-subscriptions-and-hosting.md)'s checked work. Leadership promotions beyond Writer are [ADR 0050](0050-governance-revisions-and-certification.md)'s (7.4) and stage 8's; discipline and integrity challenges are stage 10's. Code follows in parts 5.1–5.7, one PR each.

## Context

Stage 4 lets Kim subscribe to a community and her node carry it: pull its records, keep a share of its files and serve them. Her node notes, on itself, which other nodes served it something it lacked and on which days. That record makes no one anything (ADR 0047, aim 5).

Stage 5 turns checked work into **standing**: who is a Reader, who is a Writer, and who may let someone else start a thread. Nobody approves a Reader. If Alice's node and Bob's node, each already a member's, have each been served something they needed by Kim's node on three separate days in the last 30, each signs a **membership voucher** for Kim, and with two of them Kim is a Reader. They renew on their own while the work goes on, and lapse when it stops. A Writer is a Reader whom a moderator has recognized and who accepted. A Writer can **sponsor** one exact post by someone else.

Stage 7 reads the result: a roster is the community's recognized members, each with a `valid_until` taken from their vouchers ([ADR 0050, 7.3](0050-governance-revisions-and-certification.md#73-rosters)), and promoting a moderator needs a Writer recognition (7.4). Stage 6's placements check Writer status and sponsorships.

### What stage 5 must establish

Stage 3's kept evidence followed its rules and still lost what it was for, so stage 5's rules are judged by these aims, and the measured run (5.6) tests each one:

1. **Real work earns membership, and nothing else does.** Serving a member something their node requested, needed, received and checked counts. Uptime, storage, records both nodes already had, referrals, introductions, re-serving the founding record and serving your own posts don't. Nobody approves a Reader.
2. **Equal eligibility, not identical outcomes.** Someone carrying a quiet community discussing philosophy is held to the same rules as someone carrying one that shares large videos: what's counted is whether the work was needed and checked, never its size. A quiet community may still give fewer chances for useful work, whatever its size. That difference is measured and reported, never closed by manufacturing demand or by relaxing the requirements to pass a test.
3. **Newcomers can't make each other members.** A voucher counts only from an issuer who was a recognized member when they signed it, traced back to the founding members without a loop. One counted voucher per issuer, subject and community. More vouchers make standing sturdier, never weightier: one identity is one vote whatever its vouchers, roles or hardware.
4. **Standing survives ordinary life.** Renewal is automatic. A node off for a week, an issuer who leaves or lapses, or a busy month don't end anyone's standing early: an honest voucher runs to its expiry. Standing that does lapse comes back by itself when the work does, and Writer recognition with it.
5. **Same evidence, same answer.** Any two nodes holding the same records derive the same standing at the same time, whatever order the records came in and across restarts. A node missing a record shows standing as unknown and goes looking; it never treats the subject as dishonest.
6. **Only named people grant authority.** Nominations and a node's suggestions grant nothing. A Writer is made by one moderator and the candidate's acceptance; a sponsorship covers one post by one author in one community.
7. **Membership is verifiable; work stays on the node.** Anyone can check a voucher. It establishes that qualifying work occurred, not everything the two nodes did together: no transfer, requested file, day, IP address, machine or endpoint identifier, work history, view or relationship leaves the node that saw it (choice 4).
8. **Quiet communities' chances are known, and quiet costs little.** The run measures how many natural chances a small, slow, text-only community gives its members to earn and keep standing. If it's too few, that's a finding for the maintainer, not a reason to generate demand or lower a mark. No messages or records are made for standing beyond the vouchers themselves, about one per issuer and subject every 20 days.
9. **Sharing a node is allowed; its work counts once.** People who share one home node can each earn standing from it, as they choose. An endpoint's qualifying work in a community on a day counts for one identity, the same one at every receiver, fixed in advance (choice 9).

### What the code has today

Checked on main at a5bc797, with 7.1a (#389):

- **Checked work** (`db/partners.rs`, ADR 0047): per community and per serving **endpoint** (a node's relay-only media endpoint, not a person), each direction's faded bytes and the days in the last 30. Credited when a `get` answer brings records Kim lacked that pass the checking path (`community.rs`), or a complete, checked community file download (`store.rs`). At most **16 nodes on record** a community: the one with the least work is dropped. Records the subject wrote themselves count like any others.
- **From endpoint to person:** a profile lists its identity's home nodes and their media endpoints' signed bindings (ADR 0024, `binding.rs`). Nothing in the community code maps a serving endpoint to an identity yet.
- **Subscriptions:** `participation` and `withdrawal` records (stage 4), kept on the subscriber's node and served to nobody. Unsubscribing signs a withdrawal.
- **Fixtures:** `fixture_founding` lists `members`, `founders` and `writers` (7.1a). There's no founding record of a real community until stage 9.
- **The membership scope** exists in ADR 0045, closed, with no kinds.
- **Governance** (7.1a): the revision kinds and check in `osp_proto::governance`; a revision's `evidence` must be empty "until stage 5 defines a kind of evidence". Stage 7 is paused after 7.1a, with 7.1b next.
- **Vouchers** (ADR 0029): ordinary social vouchers within six steps, signed and dated. The pattern is reused; the records and meaning aren't.

## Decision

### Words used below

- **Recognized member:** someone a community counts as a Reader or above. Their **standing** has a basis: founding, or vouchers.
- **Qualifying day:** a day (UTC) on which the subject's node served the issuer's node at least one item of [qualifying work](#51-community-work).
- **Counted voucher:** of the valid vouchers one issuer signed for one subject in one community, the one with the latest `published` (on a tie, the lowest ID), among those [admitted](#one-voucher-a-period). The others count for nothing.
- **Valid at t:** a voucher is valid at time `t` when `published ≤ t < published + 30 days`, its issuer was a recognized member at `published`, and its key was current then.
- **Standing at t:** what the records say at `t`. Everything below is a function of the records held and `t`, never of when the node heard of them.

### 5.1 Community work

A new table, `community_work_days (community, subject, day)`, on the issuing node, separate from the partner record. The partner record keeps 16 nodes a community and is keyed by endpoint, both right for picking sources and wrong for vouching: in a 100-member community most members' work would fall off it.

**Qualifying work** is what the issuer's own node needed and checked, with the subject's node as the server (Doc 24: first-hand, the issuer received it):

| Served to the issuer | Counts |
| --- | --- |
| A record it lacked, of a community it subscribes to, that passed the checking path and was kept | Yes |
| A complete community file it lacked, every chunk checked (including restoring one no one else could serve) | Yes |
| A record or file whose author is the subject | No, for technical standing (choice 2) |
| A record or file the issuer already had; the founding record served again | No |
| A record that failed a check, or was refused for room | No |
| Answering `peers`, `introduce`, `have`, or a piece check | No |
| Anything the issuer served the subject | No: work counts for its receiver's voucher, not its giver's |

**Size doesn't matter; need does** (choice 1). One item a day is a qualifying day, a 300-byte reply as much as a 300 MB video. "Requested" means the issuer's node asked for it (a pull or a fetch), never that it was pushed; "needed" means it lacked it, in a community it subscribes to; "checked" means it passed the checking path or every chunk's hash.

**Your own posts** (choice 2). Writing original posts is a social contribution; carrying other people's is a technical one, and only the second earns technical standing. Serving your own posts is never held against anyone: it still keeps a peer reachable, counts in ADR 0047's partner record for picking sources, and is how your posts reach people. Original contributions are social evidence, which Writer suggestions read (5.4; threads and replies from stage 6).

**Who did the work.** The serving endpoint is mapped to an identity through that identity's latest signed profile, which lists the node and the endpoint's binding. An endpoint with no known binding credits nobody; the node fetches the profile when it next has reason to, and the work isn't counted back.

**A node shared by several people** ([below](#a-shared-node), choice 9). Kim, Sam and Jo share one ODROID.

#### A shared node

Each person contributes according to their interests: Kim's philosophy community, Sam's gardening one, and the cooking community all three follow. The safeguards, as the maintainer set them:

- **One designated identity per endpoint, community and day.** Before the day starts (UTC), the node fixes, for each community it carries, the identity its work that day counts for: the **day's worker**. It's stored on the node and never changed afterwards, whoever asks and whatever they ask for.
- **No duplicate credit.** A receiving node credits that day's qualifying work from the endpoint to the day's worker alone, so the endpoint's work in a community on one day earns standing for one identity.
- **Automatic by default.** Nobody opens the app to keep their standing. In a community only one of them carries, that person is the worker every day. In one they share, the node gives the day to whoever needs it most: the one whose standing in that community ends soonest, then the one with fewest qualifying days lately, then by key. An owner can set it otherwise in settings: give a community to one person, or weight the shares. A change applies from the next day.
- **No hardware ownership requirement.** Sharing a computer never disqualifies anyone. Each identity still needs its own two issuers and three days with each.
- **Private.** Household membership and the allocation aren't records. The day's worker is said only to a node that's about to credit work, over the endpoint's own connection.

**How a receiver learns the day's worker.** Alice's node, about to credit a day's work from an endpoint, asks it once: `worker { community, day }` on `osp/community/0`. The answer is the identity, a **day assignment** signed by the endpoint's key: `osp-worker-v0:`, community, day, identity. Alice's node accepts it only if that identity's latest profile binds the endpoint, keeps it for 30 days with the work row, and never sends it anywhere. An endpoint bound by one identity's profile needs no question.

**One endpoint telling different receivers different things.** A day assignment is fixed per receiver: a second, different signed assignment for the same endpoint, community and day, arriving at the same node, is proof the endpoint changed its answer. That node credits that endpoint's work to nobody for the day, and takes no work from it as qualifying for 30 days after, as bad data costs (dishonesty, not connectivity). The penalty is the endpoint's work eligibility at that receiver, nothing more: it removes no one's existing membership, vouchers or votes, and doesn't touch the endpoint's standing at other receivers.

**The documented limit** (accepted by the maintainer). Telling Alice's node "Kim" and Bob's node "Sam" on the same day can't be seen by either alone. Seeing it would need a public record that something is shared (a schedule, or a tag in vouchers that links days), which the safeguards rule out. So a dishonest shared endpoint can collect qualifying days for several identities faster than an honest shared endpoint following its allocation.

Whether that's a meaningful advantage over running separate endpoints is for the run to establish (5.6). An endpoint is a key, not a machine: one computer can run three homes with three endpoints, each bound to one identity, and no rule about endpoints can stop that (one key isn't one machine). The likely bound on both is the same, deliveries that members need, but that's what's measured, not assumed.

**The protections that matter most:**

- Every qualifying delivery is work that was genuinely needed and independently checked.
- A receiver never credits the same delivery twice.
- Conflicting signed assignments seen by a receiver trigger the penalty above.
- More identities don't create more demand for work: a record Alice lacked is credited once, to whoever served it first.
- Household relationships and detailed work histories stay private.

**What it shows.** That Kim, Sam and Jo share a node is visible in their profiles already, as now. A receiver that worked with the node learns which of them its work counted for, on the days it asked. Nothing goes into a voucher or any record.

**Bad data costs the days.** An endpoint that sends bytes not matching their hash in a community (ADR 0047, rule 12) loses its identity's qualifying days with this issuer and earns none for 30 days. A timeout or an unreachable node costs nothing.

**Bounds.** One row a subject a day, at most 1,000 subjects a community, kept 30 days. When the table is full, the subject with the fewest days goes. It never leaves the node.

### 5.2 Membership vouchers

A new kind in the membership scope:

```text
membership_voucher {
    subject,        // the identity vouched for
    renews,         // optional: the ID of this issuer's previous voucher for the subject
    issuer_basis,   // how the issuer was recognized at `published`:
                    //   founding, or the IDs of the issuer's counted vouchers (2 or more)
    policy,         // 0
}
```

The record's own `published` is its issue time; it's valid for 30 days from it. About 400 bytes. That's everything it says: no days, counts, sizes, files, endpoints, machines or addresses (choice 4).

**When a node issues one.** Once a day, at an hour chosen at random per node, the node checks each subject in its work table. It issues a voucher when all of these hold:

- its owner is a recognized member now;
- the subject has 3 qualifying days with this node in the last 30 (serving the community means they subscribe to it: a node serves only its active subscriptions, ADR 0047);
- the subject isn't [withdrawn](#leaving-and-rejoining) by the records this node holds;
- and the node holds no counted voucher of its own for the subject, or the one it holds is 20 days old or more (a **renewal**, naming it in `renews`).

No person approves it; it's the node's owner's voucher, signed with their signing key, as Doc 35, decision 22 says. A renewal that's due but whose work has stopped isn't issued, and is tried again each day until the old voucher expires. An owner can turn vouching off for a community (5.7); it's on by default, since a community where no one vouches keeps no members.

**When a voucher counts** (at time `t`):

1. Signed by the issuer's key certified at `published` and not revoked before it (ADR 0010, as ADR 0050 limits votes).
2. `published ≤ t`. A voucher dated ahead of a node's clock is kept but doesn't count yet; it isn't refused, so nodes don't differ by their clocks.
3. `t < published + 30 days`. It has expired at exactly 30 days.
4. The issuer isn't the subject.
5. The issuer was a recognized member at `published` ([Issuer basis](#issuer-basis)): by founding standing or vouchers. The issuer's own membership withdrawals don't enter this check ([Leaving and rejoining](#leaving-and-rejoining)).
6. It's the one its issuer's [period](#one-voucher-a-period) admits, and of those admitted and valid at `t`, the counted voucher of its issuer and subject (the latest `published`; on a tie, the lowest ID).

**A backdated voucher** is bounded by rule 5: an issuer whose standing ended can only date a voucher inside the time they were recognized, so it expires at most 30 days after their standing did. Their later renewals fail.

**An honest voucher runs to its expiry.** An issuer who lapses, leaves or is suspended after signing doesn't take back what they signed: the voucher counts until its 30 days end (Doc 35, decision 22). An issuer can't delete one: `delete` of a voucher is refused, as for ADR 0050's consent kinds. Fraud and stolen keys are integrity cases for stage 10.

#### One voucher a period

So an issuer can't fill nodes with vouchers, and so every node keeps the same ones whatever order they arrive in: time is cut into fixed **10-day periods** from the Unix epoch, and for each issuer, subject and community, a period **admits** only the voucher with the lowest ID among those `published` in it. A node holding one and receiving another for the same period keeps the lower ID and drops the other, whichever came first. Honest renewals are 20 days or more apart, so they never share a period.

#### Keeping the chain

A voucher's proof can reach far back: Kim's voucher from Alice names Alice's vouchers, which name their issuers' vouchers, and so on to founding. Dropping an expired voucher in that chain would break the proof of someone's membership today. So:

- **A voucher is kept while anything in effect depends on it:** a valid voucher, a live Writer recognition or a used sponsorship whose basis reaches it, through `renews` and `issuer_basis`, back to the nearest anchor. Those are its dependencies in ADR 0045's sense, which makes it an **essential record** under ADR 0047's budget: it goes after the community's ordinary records and files.
- **An anchor ends the chain:** founding standing, or (once 7.3 is built) a certified roster entry that covers the issuer at the voucher's `published` (below). Vouchers older than the nearest anchor, and no longer depended on, may go. Before stage 7.3, the anchor is founding, so a community's whole chain is kept; at the rate in [Consequences](#consequences), about a megabyte a year for 100 members.
- **Bound by a certified revision**, a voucher is governance evidence and is kept as ADR 0050 says.
- **Everything else** is kept while valid and for 30 days after, then goes.
- **The owner's budget is never exceeded.** A node whose budget can't hold the chain drops the oldest links first, says so to its owner, and answers as a **partial history carrier**, as ADR 0050 does. It can still derive standing from its own verified view; it just can't prove it to a newcomer, who asks another carrier.

#### Issuer basis

A voucher names why its issuer was a member when they signed it, and a node checks that by walking back:

- `founding`: the issuer had founding standing at `published` (below).
- Voucher IDs: those vouchers, each one for the issuer, valid at the outer voucher's `published`, from at least 2 distinct issuers, each checked the same way. Each must be `published` strictly earlier than the voucher naming it.

The walk always goes strictly back in time, so a cycle can't be built; the walk still keeps the IDs it has visited and refuses a voucher whose basis reaches itself, in case the rule above has a bug. It stops early at anything already established:

- **A node's own derived view.** Standing it derived earlier from checked records it doesn't check again (memoized, per identity and interval).
- **A certified roster** (once stage 7.3 is built). The issuer must have been a member at the voucher's `published`, read from the certified chain, not from one field: an entry that joined at a revision whose `as_of` is at or before `published`; no certified leave whose `as_of` is at or before `published`; and the entry's `valid_until`, as of the last certified join or refresh at or before `published`, after `published`. Before the join, or after a leave, the roster says nothing and the walk goes on through vouchers.
- **Founding standing**, the root.

**A long walk is resumable.** A node that has carried a community since its founding rarely walks more than one step. Jimmy's node, joining a community three years old before 7.3, may walk many generations of vouchers. It works in **batches of 256 records**: it fetches what's missing with `get`, checks what it can, and after 256 records pauses. Its progress is saved in a table (each voucher's state: verified with its interval, refused with the reason, or waiting on named records), so a restart doesn't lose it, and the next batch runs in a later background turn. Anything verified once is reused by every later walk. Batches are paced like other community work, at most one a community every 3 minutes and taking turns with other communities, so a long walk never crowds out sync. Meanwhile the voucher is **pending**, not invalid, and the subject's standing shows as unknown on that node (aim 5). There's no depth beyond which a walk can't finish; it ends at an anchor, at a refusal, or waiting on a record no carrier has. A circle of newcomers vouching for each other never reaches founding or a roster, so it's refused once the walk finds no root.

#### Founding standing

There are no vouchers before a community exists, and none are made up for it (Doc 24). The founding members (stage 9's founding electorate; a fixture's `members`) have **founding standing** from the community's activation (a fixture's `published`) until activation plus 30 days plus a stagger of 0–14 days, from the first bytes of `BLAKE3(community ID ‖ identity)` (choice 3). Nobody keeps standing from founding beyond its first month or so, and it grants nothing a voucher-based member doesn't have.

**Founding members start earning vouchers at activation**, not near the end of founding standing. They're recognized members from activation, so their nodes vouch for each other, and for anyone else, as soon as three qualifying days are in, and their own vouchers are ordinary ones. By the time founding standing ends, a working founding member already holds vouchers; it's a start, not a privilege.

The stagger is ADR 0050's request: founding standing ending on one day would make every founding member's roster entry expire on one day, and a quorum at risk on one day.

### 5.3 Derived standing

A node derives each identity's standing in each community it carries, in its own tables, rebuilt from records alone (ADR 0045, 2.3; Doc 35, decision 24).

| Standing | Holds at t when |
| --- | --- |
| Visitor | none of the below |
| Subscriber | an active subscription: known only on the subscriber's own node, since participation records are never published (ADR 0047, 4.1) |
| Reader | founding standing, or 2 vouchers valid at t from distinct issuers, and not [withdrawn](#leaving-and-rejoining) at t |
| Writer | Reader, and a Writer recognition the subject accepted (5.4), with no membership withdrawal or resignation since the recognition |
| Moderator | from the certified governance view (ADR 0050, 7.4), or a fixture's `founders`, who inherit it |
| Founder | from the founding record and certified governance, or a fixture's `founders` |

Higher standings include the lower ones and count once: Bob, a founder, has one vote and one roster entry, not four.

**Told apart, each with its own reason:** *lapsed* (fewer than 2 valid vouchers, with a `lapsed_at`), *withdrawn* (a public membership withdrawal, not yet reactivated), *restricted* (discipline; stage 10's records, a fixture kind until then), *pending* (evidence missing, being fetched). The app and the roster read the reason, not only the level.

**Valid until.** For each Reader, `valid_until` is when their standing ends if nothing is renewed: the second-latest expiry among their counted vouchers (one voucher left isn't enough), or their founding standing's end, whichever is later. Stage 7.3's roster entries carry it.

#### Leaving and rejoining

Decided by the maintainer on 2026-12-04 (option 1, split). Subscribing, pausing and unsubscribing stay private for someone who never held recognized membership (ADR 0047, 4.1). Leaving recognized membership is public, so every node ends Kim's standing, and what it lets her do, at the same point; rejoining is public too, and names what it ends.

```text
membership_withdrawal {
    after,        // none for Kim's first; otherwise the reactivation it ends
}
membership_reactivation {
    withdrawal,   // the withdrawal it ends
}
```

Both are signed by Kim about herself, in the membership scope, about 300 bytes, saying nothing else: no reason, no subscription, no node.

**The chain, not the clock, gives the order.** Kim's withdrawals and reactivations in a community form one chain: a withdrawal with no `after` starts it, and each link names the one before. A link counts only if its author is the author of the link it names, its `published` is later than that link's, and the link it names counts. A **reactivation** must also be dated at least 24 hours after the withdrawal it names, so leaving and rejoining over and over builds at most one pair of links a day. A **withdrawal** never waits: Kim rejoins at 9 and can leave again at noon, since giving up authority should never be held back. Where Kim's links fork, two naming the same link or two starting the chain, the lowest ID is taken at each step and the others count for nothing: a function of the records held, so every node holding them agrees whatever order they came in. Kim is **withdrawn at t** when the last link on the chain with `published ≤ t` is a withdrawal. Because each link is dated after the one it names, the chain's order and its dates never disagree. A link that names one the node doesn't hold is pending, and Kim's standing shows as unknown until it comes (aim 5).

**Rejoining** (choice 5). Once reactivated, Kim's unexpired vouchers count again, and so does founding standing still inside its window: nothing in the formula above remembers the gap. A voucher an issuer signed while Kim was withdrawn (an issuer that hadn't heard yet) counts only while she isn't withdrawn, like any other. Roles don't return: a membership withdrawal ends a Writer recognition for good (5.4), and stage 7 reads it as a roster leave and the end of any office ([7.3, 7.4](0050-governance-revisions-and-certification.md)), so becoming a Writer or moderator again takes a new recognition or revision.

**A withdrawal ends what Kim holds, never what she gave.** Her own standing ends at the withdrawal's `published`. But checks of the vouchers she signed read her standing by its basis alone, founding or vouchers, never her withdrawals ([rule 5](#52-membership-vouchers)). This is ADR 0050's lesson with consent: a date the signer chooses may only take something from the signer. If withdrawals entered the issuer check, Kim could sign a withdrawal dated last month and take back a voucher she gave Jimmy, and every voucher Jimmy signed since whose basis needed it, on down his chain. Backdating her withdrawal now only shortens her own history. Certified history is fixed whatever she signs later (ADR 0050). A sponsorship she signed is judged by stage 6's ordering rule, which covers membership withdrawals as it does sponsorship withdrawals (5.5); placements aren't enabled until then.

**What it doesn't stop, before stage 7.3.** A dishonest member who withdraws and goes on signing vouchers has them counted for as long as her own issuer basis holds. On her own, that's until her vouchers expire, at most 30 days. But dishonest members who go on renewing her vouchers keep her basis alive, and her vouchers counting, for as long as they collude. That's the collusion stage 5 already accepts ([Consequences](#consequences)), not a new one, and it can't be closed with uncertified withdrawals either way: if vouchers *for* Kim dated inside her withdrawn time stopped counting toward her basis, a backdated withdrawal would cascade just the same. Honest nodes stop vouching for her, and she for others, at once. The 5.6 run measures it with colluders.

**The cutoff, from stage 7.3.** A certified leave is the authoritative end: its `as_of` is fixed by the quorum, not by Kim. From 7.3, rule 5 also refuses a voucher whose issuer's certified roster shows a leave with `as_of` at or before the voucher's `published` and no certified rejoin after it, whatever vouchers the issuer holds. It applies forward only: vouchers dated before the leave keep counting to their expiry, so nothing legitimately given is taken back. Kim can still date a voucher just before her leave; it expires at most 30 days after it. That bound holds with colluders too. A membership withdrawal is the evidence 7.3 certifies a leave on ([Rights](#rights)).

**Signed by the node, on the owner's word.** Kim's node signs the withdrawal when she unsubscribes and its view shows she has held recognized membership since her last withdrawal; and the reactivation when she subscribes again and the chain's last link is a withdrawal, after the community has caught up (ADR 0047, so a node whose remains went learns her chain before extending it), and not before 24 hours after the withdrawal: until then she's subscribed and the app says "You'll be a member again from 9:00 tomorrow."

**Delivering the withdrawal.** Unsubscribing stops all of the community's network work at once (ADR 0047), and community sync only pulls, so nobody would ask a node that's left for its last record. The withdrawal is pushed instead:

- **An outbox.** Signing the withdrawal puts it in a table, `membership_outbox`, in the same transaction. Before the node forgets the community's peers, it copies up to 16 of them, and its contact, into the entry: a delivery list, used for nothing else.
- **A push.** A new request on `osp/community/0`, `deliver { community, record }`, carries one signed record. The receiver takes only a `membership_withdrawal` this way, through its ordinary intake and checks, and answers *held* (stored now or already) or *refused* (with the reason). It takes at most one delivery at a time from one endpoint and refuses the rest as busy. A record pushed this way is never work (5.1).
- **Bounded retries.** The node tries the list in turn, one peer at a time, each peer at most once an hour, backing off to once a day. Delivery is done when 3 distinct nodes answer *held*; from them, ordinary pull sync carries it to everyone. It gives up after 30 days. A *refused* answer removes that peer from the list; a timeout doesn't (dishonesty, not connectivity). Peers that answer *held* may also be asked `peers` for more names, within the 16.
- **Nothing else stays on.** The node doesn't pull, fetch, serve or hold anything of the community meanwhile. The outbox survives restarts, and a later reactivation empties it (the withdrawal it held stays where it reached).
- **The owner is told** while it's undelivered ("Your leaving hasn't reached other members yet") and if it gives up ("Your leaving couldn't be delivered; it'll go out if you subscribe again"). A withdrawal that never reached anyone still ends her standing on any node that later gets it, from its `published`. A node whose link lost a fork signs the next one on the chain's winner. Nothing else signs them: lapsing, pausing and a full budget don't.

**Office while lapsed.** A founder or moderator whose Reader standing lapses keeps the office and can't exercise it until standing returns (Doc 24; ADR 0050 counts their seat and refuses their approval). Formal removal is stage 8's, 10's and 12's, never a side effect of lapsing.

**Incremental, and the same everywhere.** A new voucher, recognition, withdrawal or expiry recomputes only the identities it names, plus anyone whose `issuer_basis` named a voucher that changed from pending to known. Expiry is a timer at the next `valid_until` of any identity, not a scan. A test derives the view from the same records in shuffled orders, and across a restart, and compares; a rebuild from scratch must equal the incremental view.

**Pending records.** A voucher whose basis is being walked isn't held in ADR 0045's pending table (200 a community), which a long walk would overflow. It's stored, counted against the budget like any kept record, with its state in the walk's progress table, and counts for nothing until verified. A voucher refused at the end of its walk is removed.

### 5.4 Writer

Three new kinds, in the membership scope:

- **`nomination { subject }`**: any recognized member suggests someone to the moderators. It grants nothing (aim 6). One counted per nominator and subject, for 30 days; at most 10 live nominations per nominator a community.
- **`writer_recognition { subject }`**: a moderator (at `published`, with standing then) recognizes a Reader as Writer. A moderator's later lapse or departure doesn't undo it (as with vouchers).
- **`writer_acceptance { recognition }`**: the subject accepts. Without it the recognition is an offer and grants nothing (Doc 24: candidates accept voluntarily). Like ADR 0050's acceptances, it's valid if signed within 14 days of the recognition.
- **`writer_resignation { recognition }`**: the Writer gives it up. It names the recognition it ends, so it can't be replayed against a later one (as ADR 0050's resignations do). Nothing but a new recognition the subject accepts makes them a Writer again.

**Lapse and return** (Doc 35, decision 28). A Writer whose Reader standing lapses can't start threads or sponsor; when standing comes back, Writer comes back with it, with no new recognition. A **membership withdrawal** (Kim unsubscribing as a recognized member) ends the recognition for good: Kim rejoining is a Reader again once her vouchers say so (choice 5), and a Writer again only by a new recognition ([Leaving and rejoining](#leaving-and-rejoining)). A recognition can't be retracted by a moderator in stage 5; ending one against the Writer's will is discipline, stage 10's.

**Suggestions.** A moderator's node lists candidates for its owner: Readers with live nominations, ordered by the number of distinct nominators, and Readers its own node has qualifying days with. Stage 6 adds threads and replies to it. It's a list for a person to look at, on that node only. No score is shown or sent.

**Who are moderators in stage 5.** A fixture's founders, who inherit Moderator. Moderators promoted by certified revisions come with 7.1b's derived view and 7.4. Writer recognitions name their moderator's basis the same way: `founding` or the certified revision that appointed them.

### 5.5 Sponsorship

One new kind, in the content scope:

```text
sponsorship {
    post,     // the exact signed post's object ID
    author,   // its author
}
```

Written by a Writer, Moderator or Founder with standing at `published`. It says that the sponsor read that post and lets its author place it in this community as a thread. It's bound to the post's ID, its author and the community the record belongs to, so it can't be used for another post, author or community, or for a later edit, which is another post.

Stage 5 builds the record and its check: the sponsor's standing at `published`, signature, scope. A placement must name it and be published within **14 days** of it (choice 8).

**Withdrawing, not deleting.** `delete` of a sponsorship is refused. Alice changes her mind with a signed `sponsorship_withdrawal { sponsorship }`. Delivery order is the problem ADR 0050 met with consent: Alice sponsors Kim's post, Kim places it, Alice withdraws; one node gets the placement first, another the withdrawal first, and both must end up agreeing whether the placement was authorized. That needs a rule for which came first that doesn't trust either side's claimed time (Kim could backdate her placement, Alice her withdrawal), and Doc 36's receipts (decision 33) are the likely tool. **Stage 6 defines it, and placements aren't enabled until it does.** One rule is fixed now: a withdrawal never invalidates a thread already legitimately published; it only stops future placements under that sponsorship. Its outcome (whether the thread stood, or was removed for a violation) is stage 10's evidence about the sponsor and the author, scoped to this one post (Doc 24D).

A sponsorship confers nothing else: not Writer, not standing, not other posts.

### Rights

Added to ADR 0045's table:

| Kind | Scope | Depends on | Who may write | Who may read from a node | Relayed by |
| --- | --- | --- | --- | --- | --- |
| `membership_voucher` | membership | the founding record, `renews`, `issuer_basis` | a recognized member | anyone (choice 4) | anyone carrying the community |
| `nomination` | membership | the founding record | a recognized member | anyone | anyone carrying the community |
| `writer_recognition` | membership | the founding record, the moderator's office and member bases | a moderator | anyone | anyone carrying the community |
| `writer_acceptance` | membership | its recognition | the recognition's subject | anyone | anyone carrying the community |
| `writer_resignation` | membership | its recognition | the recognition's subject | anyone | anyone carrying the community |
| `membership_withdrawal` | membership | the founding record, the reactivation in `after` | the identity leaving, about itself | anyone | anyone carrying the community, and pushed with `deliver` by its author's node |
| `membership_reactivation` | membership | its withdrawal | that withdrawal's author | anyone | anyone carrying the community |
| `sponsorship` | content | the founding record, the evidence its Writer and member bases name | a Writer, Moderator or Founder | anyone | anyone carrying the community |
| `sponsorship_withdrawal` | content | its sponsorship | the sponsorship's author | anyone | anyone carrying the community |

"Who may write" is checked at the record's `published`, against the standing the records give then; a record whose author's standing can't yet be known waits as pending. `delete` is refused for vouchers, recognitions, acceptances, resignations, membership withdrawals and reactivations, sponsorships and their withdrawals. A membership withdrawal by someone who never held standing changes nothing, and is kept like any record. `sponsorship` and `sponsorship_withdrawal` are taken in and checked in stage 5; no placement uses them until stage 6 defines their order.

7.1a's revision check gains its first kinds of evidence: `membership_voucher` for roster joins and refreshes and `membership_withdrawal` for leaves (7.3), and `writer_recognition` with its acceptance for 7.4.

### 5.6 The measured run

Marks are set in `docs/testing/p12-standing.md` before the run, against the aims, as stage 4's were. In `osp-sim` with real nodes on the simulated network, 120 days on the test clock, 3 seeds:

- **A quiet text-only community of 20** (a few posts a day, as a philosophy discussion might be) **beside a busy one sharing large videos**, same size: for each, time for a new subscriber who serves to become a Reader, how many qualifying days members get from natural work alone, and who can't keep 2 issuers in 30 days (**starvation**, reported by name, not averaged away). The difference between the two is measured and reported as it is (aim 2): the same rules apply to both, and nothing generates demand or lowers a mark to close it.
- **A shared node:** Kim, Sam and Jo on one node, each with a community of their own and one in common, allocation automatic: each one's standing, and no endpoint day credited to two identities.
- **Shared and separate nodes compared**, three identities in the same community and workload, four ways: one honest shared endpoint with automatic allocation; one dishonest shared endpoint giving different receivers conflicting assignments; three endpoints on one machine; three endpoints on three machines. For each: time to Reader, renewal success, useful work delivered, and resource use (CPU, bandwidth, storage). The gap between the dishonest endpoint and the honest one, and between it and three endpoints, is reported as measured.
- **A receiver catching a changed assignment:** two assignments for one day at one receiver: credited to nobody, the endpoint's work not qualifying there for 30 days, and nobody's existing membership, vouchers or votes changed.
- **A circle:** 10 new identities, all serving each other daily, none served to a member: Readers made, 0.
- **Self-serving:** an identity that serves only its own posts: Readers made from that, 0.
- **One machine, many identities:** 5 identities bound to one endpoint, one operator: days credited, never more than the node's own, and what it took to make them Readers compared with 5 nodes.
- **Churn and outages:** issuers going offline for 1, 7 and 30 days; an issuer leaving; members leaving and rejoining: every node showing a leaver withdrawn from the same point, and a rejoiner a Reader again from the same point; how long a withdrawal takes to reach every node, and how many never get it; a withdrawn member's vouchers counted on her own and with two colluders renewing hers, reported as they are; standing ended before its vouchers' expiry other than by the member's own withdrawal, 0; lapses that come back once work does, with the time it took.
- **Founding:** first expiries spread over the 15 days; members still Readers at day 60.
- **Order and restarts:** every node's view compared, same records, same time: differences, 0. A node that joins at day 90 derives the same standing, with how far it had to walk.
- **Writers:** a Writer lapses and returns as Writer; withdraws and doesn't; nominations alone make 0 Writers.
- **Cost:** vouchers and bytes per member per month; work-table rows; time to derive standing for 1,000 members on the ODROID M1S (or the Pixel stand-in).
- **Sponsorship under storage pressure** (from the maintainer's review of #403), measured before stage 6 enables placements: a dishonest Writer signing past the issuing limits, and one creating and withdrawing sponsorships over and over, each at a community budget already near full. For each: bytes made essential per day (a withdrawal and the sponsorship it keeps), when the community is paused for room, and what ordinary records and files it pushes out. Reported as measured; whether to bound it at intake is decided on the result.

Report: `docs/testing/p12-standing.md`.

### 5.7 App

- **Membership in plain words**, no score or progress bar: "You're a Reader in Gardeners. Your membership renews on its own while your node keeps helping." Lapsed: "Your membership lapsed on 3 March. It comes back on its own when your node has helped other members again." Unknown: "Checking your membership…".
- **Writer offers and nominations** appear in Activity: "Bob recognized you as a Writer in Gardeners. Accept?"
- **Moderators** see the suggestions list.
- **A shared node** shows each person which communities count for them, and in settings lets the owner give a community to one person or weight the shares. Automatic unless changed.
- **Vouching** on by default per community, with a switch: "Vouch for members whose nodes help yours. Your vouches are public; what your node received stays private."
- The subscribe sheet adds: "Members can see who vouched for whom."

## Order of building

Stage 4 is open: 4.6's six-day run is pending, then 4.7. 5.1 changes the work-recording path that 4.6 measures; the run uses a pinned binary, so the code doesn't affect it, but its results might change how work is credited. So:

- **5.2, 5.3, 5.4, 5.5** (records, checks, derivation) build first, with fixture work: a `fixture_work` call behind `community-fixtures` that fills the work table. Nothing there depends on hosting results.
- **5.1** after 4.6 part 1's results are in.
- **5.6** after 5.1, when work is real.
- **5.7** after 4.7, which it extends.
- **Then stage 7 resumes:** 7.1b, 7.2, 7.4 on fixture writers, then 7.3 and 7.4 on real vouchers and recognitions.

## Tests

- **5.1:** each row of the work table above; a 300-byte record and a large file each make one qualifying day; an item pushed without being asked for doesn't count; a record the subject wrote doesn't count, and still keeps the peer reachable and counts as a partner; a shared node's day credited to its worker alone; the day's worker fixed before the day and unchanged by who asks or by a settings change during it; automatic allocation gives the day to whoever's standing ends soonest; an assignment naming an identity the endpoint isn't bound to ignored; two different assignments for one day at one receiver credit nobody and block 30 days at that receiver only, leaving everyone's existing vouchers and standing as they were; assignments never leave the receiver; a voucher's bytes hold no day, size, file, endpoint or address; bad data removes days and blocks 30; a timeout doesn't; 1,000-subject bound drops the fewest days; nothing in the table is ever sent.
- **5.2:** issued on the third day and not before; renewed at day 20, and not while the work has stopped; not issued while the owner isn't a member, or with vouching off; a voucher from a lapsed issuer, dated after their standing ended, doesn't count; dated before, counts until its 30 days; future-dated, kept and counted once its time comes; self-voucher refused; expired at exactly 30 days; one counted per issuer and subject; two vouchers in one 10-day period, delivered in both orders, leave every node with the lower ID; delete refused.
- **Issuer basis:** a circle of newcomers refused once the walk ends; a basis voucher not strictly earlier refused, and a basis reaching itself refused; a walk stopped by the node's own view, by founding, and (with 7.3) by a certified roster; a roster anchor refused when the issuer joined after `published`, had a certified leave before it, or had a `valid_until` before it at the last certified transition, even if a later refresh extends it; a three-year chain walked in batches of 256, across a restart, resuming where it paused, reusing what it verified, and valid at the end; a missing record is pending, not invalid.
- **Keeping the chain:** an expired voucher a valid one depends on is kept, and dropped once a certified roster anchors past it; a newcomer verifies a current voucher from a carrier after every non-dependency has gone; at a full budget, the oldest links go first, the budget isn't exceeded, and the node reports itself a partial history carrier.
- **Founding:** founding members' nodes vouch for each other from activation; a founding member who worked is still a Reader the day after founding standing ends; one who didn't is not.
- **5.3:** each standing's row; 2 vouchers from one issuer is not a Reader; 3 issuers then one lapsing leaves a Reader; `valid_until` is the second-latest expiry; founding standing ends with its stagger; lapsed, withdrawn, restricted and pending told apart; a lapsed founder holds office and can't act; shuffled delivery orders and a restart give the same view; rebuild equals incremental.
- **Leaving and rejoining:** a membership withdrawal ends Kim's Reader standing on every node from its `published`, and a reactivation brings back her unexpired vouchers and founding standing, not Writer; withdrawal, reactivation, withdrawal, reactivation delivered in every order give the same view at every t; a reactivation dated less than 24 hours after its withdrawal, a link not dated after the one it names, by another author, or naming one that doesn't count, counts for nothing; a withdrawal 3 hours after a reactivation counts; two forks taken by lowest ID in both delivery orders; a link naming one not held is pending; a backdated withdrawal leaves every voucher Kim signed, and every chain through them, as it was; a withdrawn issuer's later voucher counts until her own vouchers expire, not after, and with colluders renewing them goes on counting (stated, and measured in 5.6); from 7.3, a voucher dated after a certified leave refused whatever the issuer's vouchers, one dated before counting to its expiry; a voucher signed for Kim while she was withdrawn counts only after her reactivation, until it expires; a node unsubscribing for someone who never held standing signs no public record, and for a former Reader signs one; resubscribing signs the reactivation only after catch-up and 24 hours after the withdrawal; the withdrawal is in the outbox in the same transaction, delivered with every peer of the delivery list but one offline, survives a restart, stops at 3 *held* answers, drops a peer that refuses, keeps one that times out, gives up at 30 days with the owner told, and leaves nothing pulled, fetched or served meanwhile; `deliver` of any other kind refused, a second at once from one endpoint refused as busy, and a delivered record not counted as work; pausing and lapsing sign nothing; delete refused.
- **5.4:** recognition without acceptance grants nothing; acceptance after 14 days doesn't count; lapse and return restores Writer; a membership withdrawal ends it, and a reactivation with valid vouchers doesn't restore it; resignation naming an older recognition does nothing; nominations grant nothing; a non-moderator's recognition refused.
- **5.5:** sponsorship by a Writer checks out, by a Reader refused; bound to its post, author and community; delete refused; a withdrawal by anyone but the sponsor refused; a placement past 14 days refused (with stage 6). From the review of #403: a sponsorship arriving before what it names waits, is kept once it's here, and counts once it's walked; a resignation and membership withdrawal the sponsor dates before it take nothing back; an honest node signs at most 10 live and 10 new in 14 days, and a dishonest 11th is still taken in.
- **On the simulated network, with real nodes:** Kim serves Alice and Bob records they lack on three days and becomes a Reader on every node; Alice goes offline and Sam's voucher carries Kim through renewal; a node joining later derives the same standing.

**Exit (from Doc 42):** the rows of [Doc 24](../24-p12-4-layered-standing-and-sponsorship.md)'s table (part G) that don't need elections: technical-only work in a text-only community; circles and repeated issuers; extra vouchers and an issuer losing standing; renewal, lapse, outage, leave and rejoin; a founder's standing lapsing; a sponsored newcomer with moderators offline (the sponsorship's check here, its placement in stage 6); a Writer who stops posting; nominations and suggestions; records out of order or missing; quiet communities and privacy. Frozen electorates are stage 8's; fake identities and dishonest established members are measured, not prevented (below).

## Choices for the maintainer

Choices 1, 2, 3, 4, 6, 8 and 9 decided by the maintainer on 2026-12-04, with the additions noted; 5, 7 and 10 taken as leaned the same day.

1. **What makes a qualifying day.** **Decided: any one item that was requested, needed, delivered and checked, with no byte minimum.** The maintainer: someone carrying a small community discussing philosophy should have the same opportunity to earn standing as someone carrying one sharing large videos. Clarified: the aim is equal eligibility, not identical outcomes. A quiet community may give fewer chances whatever its size; 5.6 measures that difference against a busy one without manufacturing demand or relaxing the requirements to pass (aim 2).
2. **Serving your own posts.** **Decided: doesn't count for technical standing.** Original posts are a social contribution; carrying and distributing other people's is a technical one, and the distinction stays. Added: nothing discourages hosting your own content: it still keeps a peer reachable, counts for picking sources, and counts as social evidence (5.1).
3. **Founding standing and its stagger.** **Decided: 30 days from activation, plus a deterministic 0–14 days,** so the founding roster doesn't lose standing all at once. Added: founding members start earning ordinary vouchers at activation, not as founding standing nears its end, and nobody keeps special membership privileges for having founded the community ([Founding standing](#founding-standing)).
4. **Who may read vouchers, nominations and recognitions.** **Decided: anyone.** Membership must be independently verifiable. Added: a voucher establishes that qualifying work occurred, not everything the two nodes did together. It discloses no individual transfers or requested files, no IP addresses or machine identifiers, no detailed work history, and no private viewing or relationships (aim 7; the voucher's fields in 5.2). What it does show: that Alice vouched for Kim in that community.
5. **Rejoining after unsubscribing.** **Taken: unexpired vouchers count again; roles don't.** Doc 35 (decision 28) keeps unexpired work evidence and ends roles. So Kim back within a month is a Reader at once, and a Writer only by a new recognition. Amended 2026-12-04: leaving and rejoining are public signed records once Kim has held recognized membership ([Leaving and rejoining](#leaving-and-rejoining)).
6. **How far a node walks an issuer's basis.** **Decided: batches of 256 records, never a depth limit.** A node joining a three-year-old community pauses after 256, keeps its progress, resumes in a later background turn, reuses what it verified, detects cycles and bounds its resource use ([Issuer basis](#issuer-basis)). Added: a voucher can depend on much older ones, so the chain is kept until a certified roster anchors past it, within the owner's budget ([Keeping the chain](#keeping-the-chain)).
7. **Writer recognitions in stage 5.** **Taken: a Writer can resign; a moderator can't retract.** Retraction against a Writer's will is discipline, with its appeal (stage 10).
8. **How long a sponsorship lasts.** **Decided: 14 days to be placed.** The maintainer replaced deletion: it had ADR 0050's ordering problem, one node getting the placement first and another the deletion. Now a sponsor withdraws with a signed record; stage 6 must define deterministic publication and withdrawal semantics before placements are enabled; and a withdrawal never invalidates a thread already legitimately published ([5.5](#55-sponsorship)).
9. **A node shared by several people.** **Decided: flexible allocation, with the maintainer's safeguards, and the cross-receiver limit accepted as documented:** one designated identity per endpoint, community and day, never changed afterwards or by who asks; no duplicate credit; automatic by default; no hardware ownership requirement; household and allocation never public. Taking turns isn't required: each person contributes to the communities they care about, and shares the ones in common ([A shared node](#a-shared-node)). The maintainer's technical point: one row per person per day doesn't stop an endpoint telling Alice's node "Kim" and Bob's "Sam". The assignment is signed and bound to the endpoint, and a change seen by one receiver is penalized; one told apart to different receivers can't be seen without a public record. Such an endpoint can collect days for several identities faster than an honest shared one; whether that beats separate endpoints is measured, four ways (5.6). The penalty is the endpoint's work eligibility at that receiver, never anyone's membership or votes.
10. **The order of building.** **Taken: as in [Order of building](#order-of-building):** records and derivation now, 5.1 after 4.6 part 1's results, stage 7 after stage 5.

## The maintainer's review (2026-12-04)

Besides the choices, three corrections, each now in the text:

- **Voucher intake didn't depend on arrival order.** Refusing a third voucher within 10 days kept whichever two came first, so nodes could keep different ones. Now each 10-day period admits the voucher with the lowest ID ([One voucher a period](#one-voucher-a-period)).
- **A certified roster as historical proof** checked `valid_until` alone. Now it checks that membership covered the voucher's `published`: the join before it, no certified leave before it (amended: no withdrawal record either, see the amendment below), and the `valid_until` certified as of then ([Issuer basis](#issuer-basis)).
- **The 30-day expiry** is now one of 5.2's numbered checks, not only a definition.

### Amendment: leaving membership is public (2026-12-04)

The spec had unsubscribing sign only ADR 0047's private withdrawal. Other nodes, which count Kim as a Reader from her public vouchers, would never see it, so her standing and Writer recognition would run on everywhere until they expired. The maintainer chose option 1, split: subscriptions, pauses and unsubscriptions of people who never held recognized membership stay private; leaving recognized membership is a new public signed record, rejoining a public reactivation naming it; unexpired vouchers count again and Writer and leadership roles don't return; the result is the same in any arrival order and can be checked at any past time. Written into [Leaving and rejoining](#leaving-and-rejoining), 5.2's issuing conditions, 5.3's table, the rights table and the tests. Participation records are no longer part of anyone's public standing: Subscriber is known only on the subscriber's own node.

**A withdrawal never takes back what its author signed.** The issuer check of rule 5 ignores uncertified withdrawals, and the certified-roster anchor no longer reads them, so a backdated withdrawal can't cancel vouchers the leaver gave others (and the chains built on them).

The maintainer's review of the amendment, three corrections, each now in the text:

- **The limit isn't 30 days.** The draft said a withdrawn member who keeps vouching is counted for at most 30 days. Colluding members renewing her vouchers keep her basis alive indefinitely. Stage 5 states that as it is; from 7.3 a certified leave is the authoritative cutoff for vouchers dated after it, without taking back earlier ones ([Leaving and rejoining](#leaving-and-rejoining)).
- **Leaving never waits.** The draft's 24 hours applied to every link. It applies to reactivations only; a withdrawal may follow a reactivation at once.
- **The withdrawal has to arrive.** Unsubscribing stops all community networking, and sync only pulls. A withdrawal now goes into a durable outbox and is pushed with `deliver`, with bounded retries, until 3 nodes hold it, without the leaver staying subscribed or hosting anything.

## Decided while building

Code is built from this ADR, so details settled while writing it are recorded here.

- **5.2 comes in three PRs.** 5.2a puts the voucher kind and its rules in `osp-proto` (`standing.rs`), as plain functions the node and `osp-sim` both call: the field checks, validity at `t`, periods and admission, founding standing with its stagger, the issuer-basis walk, and recognized-at-`t` with `valid_until`. 5.2b adds the node's intake and the walk's saved progress (`db/community_walk.rs`). 5.2c adds keeping the chain and issuing from the work table (`fixture_work` until 5.1). Until 5.2b a node refuses vouchers on intake, as it does any kind it can't check.
- **A voucher waits only for its founding record.** The vouchers its basis names aren't dependencies at intake: a long chain would fill the pending table. It's stored, counts for nothing and isn't served until its walk finds it valid. Ordinary pulls bring what it names, since peers serve the valid vouchers they hold, and a newly stored voucher sends any voucher waiting on it back to be walked.
- **The node walks oldest first.** Each pull round, after a community's sync, the node walks one batch of up to 256 of its undecided vouchers in `published` order. Bases name only strictly earlier vouchers, so those a voucher names have usually been decided before it's reached, and a step rarely goes further back. A batch that pauses inside a voucher's basis simply stops; the further-back voucher it paused at is older, so the next round starts there. This replaces carrying a stack of targets between batches: there's nothing to save but the verdicts.
- **A refused or displaced voucher's record goes; its row stays.** So a voucher naming it is judged the same way on every node, whether that node saw it or not, and it isn't taken in again. A voucher refused at intake because its period already admits a lower ID gets the same displaced row it would have had arriving first, so arrival order changes nothing. These rows go once nothing held names them and they're 60 days old (30 days valid, 30 more, as for an unneeded voucher), or past the newest 10,000 of a community: fresh keys are free, so vouchers that will be refused are too, and this keeps their rows to about 2 MB. **Stated limit:** a late copy of a voucher whose row has gone is judged afresh. It can't count beyond its 30 days, and a period's lower ID still wins, so this matters only for a twin arriving after 60 days or 10,000 newer refusals.
- **A voucher can't be deleted, and an early delete is ignored.** A delete of a voucher is refused at intake, and one stored before its target never takes the voucher out of the live view: an honest voucher runs to its expiry.
- **Catch-up reads the membership scope.** A community catching up after its records were removed (ADR 0047 §4.5) waits for membership as it does for content, since standing is derived from vouchers.
- **From the maintainer's approval of the withdrawal amendment (#392):** a certified rejoin restores voucher issuing only from its date, never vouchers dated in the withdrawn gap (the 7.3 cutoff); and a `busy` answer to `deliver` is a temporary failure: retried, with the peer kept (the 5.3 outbox).
- **`renews` isn't a dependency.** Validity never reads it, and as a dependency it would keep every renewal before it for good. A voucher's dependencies are its founding record and the vouchers its basis names.
- **An issuer basis names 2 to 8 vouchers,** distinct, and never the one it renews.
- **A basis voucher that doesn't count is passed over, not held against the voucher.** If Bob names three vouchers and one turns out to come from an issuer without standing, the other two still show he was a member. The voucher is valid once two distinct issuers' named vouchers count; refused if, with all of them known, fewer do; waiting if a missing one could still make the difference.
- **A walk steps, and every step makes progress.** A step looks at up to 256 vouchers not already decided. If it runs out first, it names the undecided voucher it was about to look at, and that's walked next; every step decides the voucher it starts from or names one further back, and bases go strictly back in time, so the walk finishes at any batch size. Verdicts are kept, waiting ones too, with the vouchers they wait on; a waiting verdict is dropped when one of those arrives.
- **Dates come from the signed record.** The store clamps a record's date to its arrival for ordering; standing reads `published` from the record's own bytes, so a voucher dated ahead is the same on every node.
- **Keeping the chain, as built (5.2c).** A voucher its walk found valid is an essential record, and so is any voucher a held record names; before 7.3 that keeps the whole chain. Any other voucher goes 60 days after its `published`. After that it's taken in again only if a held record names it or a walk waits for it; otherwise a peer still keeping it as a link would send it back every time its list started over. These removals pick no new epoch, as the walk's refusals don't.
- **At a full budget (5.2c).** When a community's essential records alone don't fit its share, its oldest expired vouchers go before it's paused, links included, only as many as are needed. The node then takes in no voucher dated at or before the newest it removed, so pulls don't bring them back. It tells its owner it "keeps only recent membership history: raise the budget to keep all of it", and keeps the verdicts it reached. Answering as a partial history carrier waits for 7.1's `latest`; until then the node just doesn't serve what it dropped. Pausing for room clears the mark, since everything is fetched again.
- **5.3 comes in three PRs.** 5.3a puts the two link kinds and the standing rules in `osp-proto` (`standing.rs`: `chain`, `withdrawn_since`, `standing`, `next_change`) and adds the node's intake of the links. 5.3b adds the node's derived standing table, kept incrementally and checked against a rebuild, and the withdrawn check in vouching. 5.3c adds signing on unsubscribe and resubscribe, the outbox and `deliver`.
- **A link is checked against the link it names when it arrives (5.3a).** A withdrawal's `after` and a reactivation's `withdrawal` are dependencies, so a link waits in the pending table for the one it names (links are few, unlike a voucher's basis). Once that one is here, the link is refused unless it follows it: the same author, the other kind, the same community, dated later, and a reactivation 24 hours after its withdrawal. That reads only the two records, so every node decides the same. Which links count where Kim's fork is read from all of them, by lowest ID.
- **Links are essential and can't be deleted (5.3a).** Dropping one for room would make a leaver a member again, or a rejoiner withdrawn, so withdrawals and reactivations are essential records. A delete of one is refused, and one that came first counts for nothing, as for vouchers.
- **The reason when someone isn't a member (5.3a).** Checked in this order (from 5.3b, a waiting link of their own first: see below): withdrawn, restricted, member, pending (an undecided voucher valid then), lapsed, never. *Withdrawn* shows whenever the chain says so. For someone who never held standing it changes nothing they can do: they're a Visitor either way. *Lapsed* carries the last time membership ended: a voucher expiry, founding standing's end or a withdrawal, whichever came last.
- **Roles from a fixture end with a withdrawal (5.3a).** A fixture's founders and writers stand in for certified offices and recognitions, so a withdrawal dated after the role began ends it for good, as it will for real ones (7.3, 7.4). A lapsed holder keeps the office, and can't act on it.
- **Issuing (5.2c).** The work table is `community_work_days`: one row a subject a day, kept 30 days, at most 1,000 subjects a community. When it's full, the subject with the fewest days goes, then the one whose last day is earliest. `fixture_work` fills it until 5.1. The node's hour is drawn once and kept; it vouches on the first pull round at or after that hour each UTC day. The basis it names is the owner's founding standing while that lasts, and otherwise the owner's counted vouchers valid then: the latest of each issuer, most recent first, up to 8. It doesn't sign when its latest voucher for the subject is in the same 10-day period, which would only displace one or be displaced. From 5.3b it signs nothing for a subject its standing table shows withdrawn. The vouching switch is kept per subscription, on unless turned off; the owner's control for it comes with 5.7.
- **The standing table (5.3b).** `community_standing` holds each identity's standing in each subscribed community as of the node's last refresh, with when it next changes if no record comes (`next_change`). Triggers mark as dirty every identity a change names: a voucher for it taken in, walked, displaced or gone, a link of its own stored or gone, and a whole community when its founding record comes or goes. A link going into the pending table is named in `community_pending_links` as it goes in, and marks its author when it comes and when it goes. Each pull round, after the walk, the node reads only the dirty marks and, through an index, the rows whose `next_change` has come (the timer), and recomputes those: a round with nothing to do reads no row, and the tests count the rows read as well as those recomputed. A refresh only runs forward in time. A rebuild from scratch must equal it, after any arrival order and across a restart. An identity the records say nothing about has no row and reads as a Visitor who was never a member; once its expired vouchers go (60 days), so does its `lapsed_at`. Subscriber isn't in the table: only the owner's own node knows it, and adds it.
- **A link waiting for the one it names makes standing unknown (5.3b).** Kim's reactivation that came before the withdrawal it names could change any of what her held chain says, so while one of her links waits, her status is *pending*, ahead of everything else in the order above, and she can do nothing a member does. Only her own signed links can do this, so nobody else can make her unknown.
- **Discipline in a fixture (5.3b).** Until stage 10, a fixture founding record's `restricted` list stands in for discipline, for the community's life. It may name anyone, not only founding members, since a member by vouchers can be restricted too.
- **Who vouches (5.3b).** The owner's node vouches only while the table shows the owner a member: not withdrawn, restricted or pending. It refreshes the table first, so a link that came this round counts. A subject withdrawn gets no voucher, and one with a withdrawal or reactivation still waiting for the link it names is deferred until it's resolved, since it may be a withdrawal. A newcomer whose vouchers are still being walked isn't held back.
- **When leaving is public (5.3c).** The node signs a withdrawal on unsubscribing if the owner has held recognized membership since their last withdrawal: a member now, or lapsed since, read by founding standing and vouchers whatever a restriction says. The chain is read from the links stored and the owner's own copies (below), so a link of the owner's waiting for one their node signed is placed all the same. Vouchers that showed membership go after 60 days, or sooner for room, so each round the node also notes the latest time it saw its owner hold membership in each community (`membership_held`, private, kept after the vouchers): a note after the last withdrawal makes leaving public too. Someone with none of this never held standing, and leaves privately.
- **Undecided leaving (5.3c).** If a link of the owner's waits for one their node never signed (signed on another of their machines), the chain can't be known. The subscription ends all the same, nothing is signed, and the intent to leave is kept on the node only (`membership_departures`). Nothing is hosted for it and nothing is sent. With it, the node keeps every signed link of the owner's it held then, stored or waiting (`membership_departure_links`), since the records go with the remains and the pending table lets a waiting link go after 20 minutes. Rejoining through a peer that never had them can't make that evidence disappear: they're stored again with the owner's own links, and the leaving is decided only once every one of them is held. Then it's decided as of when they left: if public, the withdrawal is signed then, and the reactivation follows 24 hours later. Until it's decided the node signs no link and vouches for no one there, and the owner is told: while unsubscribed, the leaving shows as unsettled; subscribed, the subscription says "your earlier leaving isn't settled" (from the maintainer's review of #399).
- **One transaction (5.3c).** Deciding, signing, keeping the withdrawal, queueing it with its delivery list and ending the subscription (its peers and cursors with it) happen in one transaction, before the peers are forgotten. A crash leaves the node either still subscribed with nothing signed, or not participating with the withdrawal queued.
- **The owner's own links are kept apart (5.3c).** Every withdrawal and reactivation the node signs is kept for good in `membership_own`, apart from delivery and from the budget (a few hundred bytes each). Remains keep them too, as ADR 0047's item 6 says, but remains can go. The delivery list is up to 16 reachable peers, the most recently served first, and every contact the owner gave. When delivery ends, with 3 holding it or after 30 days, the list goes; how it ended and how many held it stay.
- **Answers to `deliver` (5.3c).** *Held* once the record is stored, now or before. *Refused*, and the peer dropped, when it fails a check, isn't a `membership_withdrawal`, is in another community, or the node doesn't carry the community. Anything else is temporary, like *busy*: a record that would wait for the link it names, no room, or the pending table full. The leaving node pushes from its media endpoint, which is one endpoint for the node, so "one at a time from each endpoint" holds it to one.
- **Rejoining (5.3c).** A new subscription is "rejoining" until a peer's membership list has been read to its end, as well as caught up, so a node whose remains went, which doesn't mark a catch-up, still learns the chain before extending it. Meanwhile it signs no link and vouches for no one. Each round, the owner's own links are stored again, the earliest first, so pull sync carries any that didn't get out, and a peer that never got the withdrawal can't make the owner a member again before the 24 hours, or give back a role. Nothing that acts on membership (vouching, signing a withdrawal or reactivation, and from 5.4 the Writer actions) happens until every link the node keeps for the owner is held in the store again: one waiting for a link it names, or refused for room, holds it all back, and the subscription says so (from the maintainer's review of #399). Asking peers that answered *held* for more names, which this ADR allows but doesn't require, is left out for now.
- **5.4 comes in two PRs.** 5.4a puts the four kinds and their rules in `osp-proto` (`writer.rs`: `answers`, `writer_terms`, `moderator_counts`, `nomination_admits`) and adds the node's intake. 5.4b has the standing table read recognitions, adds the suggestions list and the owner's actions.
- **A recognition names its moderator's basis (5.4a).** `moderator_basis` is `founding` or `revision { revision }`; a revision basis depends on that revision. Nodes refuse a revision basis until 7.4, as they refuse any kind they can't check. On intake a founding basis needs its author among the founding record's founders (a fixture's `founders` in stage 5): that reads only the founding record. Whether the moderator was a member at the recognition's `published` is read from the `member_basis` it names (below). Nobody recognizes or nominates themselves.
- **Answers are checked against their recognition on intake (5.4a).** An acceptance or resignation depends on the recognition it names, so it waits in the pending table for it, then is refused unless it's by the recognition's subject, in the same community, dated at or after it, and an acceptance within 14 days of it. That reads only the two records, as for links.
- **Writer terms (5.4a).** A recognition its subject accepted gives one term: from the earliest acceptance (lowest ID on a tie) until the earliest resignation naming it, if any. A resignation dated before the acceptance means it never began. A membership withdrawal dated at or after the *recognition* ends the term for good, so one between the recognition and the acceptance ends it too. Standing reads the terms; a fixture's writers are open terms from activation. The subject's standing is read when Writer is used, not at the recognition: a recognition of someone who isn't yet a Reader grants nothing until they are.
- **Nominations on intake (5.4a).** A node takes a nomination only if the records it holds show the nominator a member when it arrives, or still being walked towards it (read from the records, not the table, which may not have been refreshed since they came: 5.4b), so fresh keys can't fill the store; and only if, with the nominator's nominations already here, they'd at no time have two live for one subject or more than 10 live (`nomination_admits`). A node that signs within those limits has all of them taken in any order. **Stated limit:** a nominator signing past them can make what nodes hold differ, and a nomination arriving after its author lapsed is refused; nominations grant nothing and feed only a moderator's own list, so neither changes anyone's standing. Nominations are ordinary records for room and can be deleted by their author.
- **Kept and served (5.4a).** Recognitions, acceptances and resignations are essential for room and can't be deleted, like links. All four kinds are served to anyone carrying the community.
- **Writer in the standing table (5.4b).** A recognition is kept by subject and by moderator as it's stored (`community_recognitions`). A recognition coming or going, or an acceptance or resignation, marks its subject dirty. Whether a recognition counts is read from what it names (below), never from the table, so it's the same whenever it's read. When a moderator's vouchers are walked, the refresh also recomputes every subject they recognized, since a named voucher found valid can make a recognition count. The clock alone changes no past standing, so a moderator recomputed only because their time came marks nobody.
- **Suggestions (5.4b).** Only for an owner holding an office. Listed: Readers (not Writers already, never the owner) with a live nomination whose nominator was a member at its `published`, by the number of distinct such nominators; then Readers whose nodes have a qualifying day in the work table. Each line says which: "nominated by 2", "their node served yours". Nothing is stored or sent.
- **The owner's Writer actions (5.4b).** `osp community nominate | recognize | offers | accept | resign | suggestions`, each a control request. The node signs only what its own checks pass, and the record then goes through ordinary intake. Nominating needs the owner a member now. Recognizing needs a founder with standing (revision-appointed moderators come with 7.4), a subject who is a Reader and not yet a Writer, and no offer of the owner's to them still open. Accepting names an open offer to the owner. Resigning signs one resignation for every recognition the owner accepted and hasn't resigned. All need the subscription active, and all but resigning need the owner's own membership settled here: their links held again and any earlier leaving decided (5.3c). Giving a role up never waits.
- **Historical grants and current authority (from the maintainer's review of #403).** Whether a grant counts and whether a node may sign one now are different questions, and are read differently. *A grant counts* by the evidence it names, alone: a recognition names `member_basis`, the moderator's founding standing or 2 to 8 vouchers for them, as a voucher's issuer basis does, and its office basis (a founder by the founding record, not restricted by it). `recognition_check` reads those, and never the moderator's own withdrawals, resignations or lapses, so nothing they sign later, whatever date they give it, takes back a Writer they made: "a withdrawal ends what Kim holds, never what she gave", as for vouchers. *A node may sign one now* only with current authority, read from the owner's standing now (`moderator_counts`: a member, holding the office), and names the owner's basis now, as its vouchers would.
- **Named evidence is waited for, never guessed (corrected for 5.4 on review of #403).** The vouchers a recognition's basis names are dependencies: a recognition waits in the pending table until each is here, a voucher counting as here once its walk has a row, even after its record went. Missing evidence is pending, never a refusal. Once they're here: a basis that plainly fails (founding standing it didn't have, vouchers that weren't valid then or aren't about the moderator) is refused; one whose vouchers are still being walked is kept and grants nothing until they're found valid. Named vouchers are kept with the recognition, as dependencies. A node that has lost one reads the basis as unknown, never as failed. Before this, 5.4 read the moderator's whole standing at the recognition's date, and a withdrawal the moderator backdated before it undid the Writer it made. **Stated limit:** the records can't show when a dishonest former moderator really signed, so one who left can still date a recognition inside the time their basis covers, as a withdrawn issuer can a voucher, until 7.3's certified leaves.
- **5.5 is one PR, rebuilt on review (#403).** `osp-proto`'s `sponsorship.rs` holds the two kinds and their rules; the node's side is `db/community_sponsorship.rs` and `osp community sponsor | unsponsor`. Nobody sponsors their own post: a Writer starts their own threads.
- **A sponsorship names its evidence (5.5).** `writer_basis` says why the sponsor is a Writer, Moderator or Founder: `founding` (the founding record makes them a founder or Writer it doesn't restrict: a fixture's `founders` or `writers` in stage 5), `recognition { recognition, acceptance }`, or `revision { revision }` (refused until 7.4). `member_basis` says why they were a recognized member at its `published`, as a voucher's issuer basis does. Everything named is a dependency: missing evidence waits in the pending table and is fetched, never refused. Once it's here, `sponsorship_check` reads it alone: the recognition must be of the sponsor and count by what *it* names, the acceptance theirs, answering it within 14 days and dated no later than the sponsorship; and the member basis must hold then. Plainly failing evidence is refused; vouchers still being walked leave it kept and not yet counting (`sponsorship_counts`: counts, doesn't, or not yet known). Named evidence is kept with it, as dependencies; a node that has lost some reads it as not yet known, never as not counting.
- **Historical grant, current authority (5.5).** A sponsorship counts by its named evidence, and the sponsor's own later records (a membership withdrawal, a resignation, a lapse) are never read, so nothing they sign afterwards, whatever its date, takes it back. The owner's node signs one only with current authority (`may_sponsor`: a member, and a Writer, Moderator or Founder, their membership settled here), naming their bases as of now. **Stated limit:** basis verification shows the sponsor could sponsor at the date the sponsorship gives, not when they really signed: a dishonest former Writer can date one inside the time their basis covers. Stage 6 must settle this before enabling placements.
- **Issuing limits, for signing only (5.5).** An honest node signs at most 10 live sponsorships (placeable and not withdrawn) per owner per community, and at most 10 new in any 14 days, since withdrawing and replacing would otherwise get round the first. Withdrawals are never limited. Nodes don't enforce either on intake: what a node holds depends on what arrived when, and refusing by count, or displacing one already taken, would make nodes differ or undo a legitimate grant. What a dishonest node can do past them is measured in 5.6 under storage pressure.
- **A withdrawal on intake, and room (5.5).** A withdrawal depends on its sponsorship and is refused unless it's by the sponsor, in the same community, dated at or after it. Neither kind can be deleted. A withdrawal is essential for room, since losing it would let placements through again; the sponsorship it names, and that sponsorship's evidence, are kept with it as dependencies. A sponsorship nobody withdrew is ordinary for room; from stage 6 a placement that names it keeps it the same way. **Stated limit:** creating and withdrawing over and over turns ordinary records into essential ones, bounded for an honest node by the issuing limits; measured in 5.6.
- **What stage 6 must do before placements are enabled (5.5).** Its ordering rule must cover everything that could come after a placement, not only an explicit sponsorship withdrawal: the sponsor leaving membership, resigning as Writer, losing standing or an office, and, from stage 10, discipline. None of these, however dated, may invalidate a thread already legitimately placed; they only stop later placements. And it must settle when a sponsorship was really signed (above), without trusting either side's claimed time; Doc 36's receipts (decision 33) are the likely tool.

## Consequences

- Membership needs a working node: an identity without one, or whose node is never chosen to serve, can't become a Reader. That's the network stance (a desktop node required), and 5.6 shows who it leaves out. A node can be shared by a household.
- Every recognized member's node vouches about every 20 days for each member who serves it. A 100-member community makes roughly 150–300 vouchers a month, about 100 KiB. Until stage 7.3 anchors the chain, a carrier keeps all of it: about a megabyte a year.
- Vouches are public: who vouched for whom in a community is visible to anyone who looks. What was served, when and how much never leaves the node.
- **What this doesn't stop.** Two vouchers from established members, each served on 3 days in 30, are cheap for someone who's already a member: Mallory, a Reader, can vouch for her own second identity once it serves her. Each such identity still has to serve a second member who isn't hers. Distinct identities don't prove distinct people, and established members can collude (Doc 24): until stage 7.3's certified leaves, colluders can also keep a withdrawn member's vouchers counting ([Leaving and rejoining](#leaving-and-rejoining)). The run measures what it costs to gain a third of a community's members this way, which is the cost of ADR 0050's fault assumption; how cheaply identities can be made stays the P15 Sybil review's question. Stage 5 adds no identity checks.
- Standing on a node that joined late can show as unknown for a while, until it fetches what it needs.
- Quiet communities give fewer chances to serve something needed. 5.6 reports how many fewer. If members starve, that comes to the maintainer as a finding: any change to the rules is decided on its merits, never made to pass a test, and never by inventing traffic.
