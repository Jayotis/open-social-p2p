//! A thread is closed and opened again. A node that heard of it late gets
//! the replies it missed, and is listed nothing older (ADR 0049, 6.3,
//! amended 2026-12-29), on the simulated network with real nodes.
//!
//! Gardeners has talked for days about Alice's post "Tomatoes are in": Jo
//! and Gail said 300 things under it, and Alice's, Jimmy's and Kim's nodes
//! hold them all. Kim's node reads the lists of the other two through
//! endpoints the test runs, which pass everything on and note each page
//! of discussion: what it was asked with, and what it listed.
//!
//! Jimmy's node never hears that the thread was closed, and takes what's
//! said in it. It stands for a peer whose list of discussion is read a
//! moment after its list of closures, when more has reached it.
//!
//! - **Her node declined them.** It holds the closure, and is offered
//!   Jo's answer and Gail's answer to that, both from after the
//!   reopening. The reopening comes, and at the next pull her node holds
//!   both. Each peer was asked for its list once more, dated from the
//!   reopening, and nobody listed one of the 300 again.
//! - **Her node let one go.** It has Jo's answer before it hears of the
//!   closure that came before it. It lets it go for the closure, and has
//!   it back after the reopening.
//! - **What's new doesn't wait.** Six replies are to be read again from a
//!   peer that lists one to a page, more than a pull has pages for. One
//!   said meanwhile comes first, and each of the seven is listed once.
//! - **A reopening dated back.** Gail is a founder too, and dates one four
//!   days back. Her node is listed what was said since then, and no
//!   further back than its horizon.
//! - **To the millisecond.** Jo's clock is ten minutes ahead of Jimmy's
//!   node, the most it takes, and he signs a reply with the very date of
//!   the reopening. Jimmy's node dates it ten minutes earlier. Kim's
//!   node gets it. A peer asked with that date itself doesn't list it,
//!   and one dated a millisecond before isn't listed to her node.
//! - **In the middle of a page.** Alice's own node reads a page of
//!   Jimmy's list, and passes Gail's reply by for the closure. She opens
//!   the thread before the page is done with. It's read again, and her
//!   node has the reply.
//!
//! The clock is moved and held here, so this file holds one test.

#[path = "support/discussion.rs"]
mod discussion;
#[path = "support/replies.rs"]
mod replies;

use discussion::{DAY, HOUR, Liar, Lie, MINUTE, Page, media, now, pass, sign, start, write};
use osp_node::{
    GoneWhy, Node,
    community::{CameAs, Received, StandingEvent},
    simnet::SimNet,
};
use osp_proto::{
    CommunityBody, CommunityId, ObjectId, Payload, SecretKey, SignedObject,
    closing::{ThreadClosure, ThreadReopening},
    community::{
        CommunityDelete, CommunityRequest, CommunityResponse, Participation, Scope, thread_id,
    },
    reply::{AHEAD_MS, Reply, ReplyText, SALT_BYTES},
    rpc::ClientRequest,
    standing::IssuerBasis,
};
use replies::*;

/// A member of Gardeners whose key the test holds, and their declaration.
struct Member {
    key: SecretKey,
    declaration: ObjectId,
}

impl Member {
    fn declared(key: SecretKey, community: CommunityId, nodes: &[&Node]) -> Member {
        let body = CommunityBody::Participation(Participation {});
        let declared = sign(&key, Some(community), body, now());
        for node in nodes {
            write(node, &declared);
        }
        Member {
            key,
            declaration: declared.id(),
        }
    }

    /// What they say under the post, or under `parent`, signed with the
    /// date `at`: on `node` as if their own node had sent it there.
    fn says(
        &self,
        node: &Node,
        (community, post): (CommunityId, ObjectId),
        parent: Option<ObjectId>,
        text: &str,
        at: i64,
    ) -> ObjectId {
        let text = ReplyText::new([7; SALT_BYTES], text);
        let body = CommunityBody::Reply(Reply {
            thread: thread_id(&community, &post),
            parent,
            declaration: self.declaration,
            basis: Some(IssuerBasis::Founding),
            text: text.hash().unwrap(),
            profile: false,
        });
        let said = sign(&self.key, Some(community), body, at);
        let received = node.receive_reply(&said, &text).unwrap();
        assert!(matches!(received, Received::Stored { .. }), "{received:?}");
        said.id()
    }
}

/// The last reopening `node` holds: its ID, and its date as signed.
fn reopening(node: &Node, community: CommunityId) -> (ObjectId, String) {
    let live = node.community_live(&community).unwrap();
    let mut found = live.into_iter().filter_map(|id| {
        let obj = node.community_record(&id).unwrap()?;
        match obj.stored_payload() {
            Ok(Payload::Community(record))
                if matches!(record.body, CommunityBody::ThreadReopening(_)) =>
            {
                Some((id, record.published))
            }
            _ => None,
        }
    });
    found.next_back().expect("a reopening")
}

/// `node` pulls from each of `peers` in turn. The pages of discussion it
/// asked each of them for.
async fn reads(node: &Node, community: CommunityId, peers: &[&Liar]) -> Vec<Vec<Page>> {
    let mut read = Vec::new();
    for peer in peers {
        node.pull_community_from(&community, peer.id())
            .await
            .unwrap();
        read.push(peer.pages());
    }
    read
}

/// Every record those pages listed, in order.
fn listed(pages: &[Page]) -> Vec<ObjectId> {
    pages.iter().flat_map(|p| p.listed.clone()).collect()
}

/// The pages are the list as any pull reads it, from where the node was
/// in it, with nothing new there; and once more from its start, asked
/// with the date `since_ms`, naming `replies` and nothing else.
#[track_caller]
fn read_once_more(pages: &[Page], since_ms: i64, replies: &[ObjectId]) {
    let [usual, again] = pages else {
        panic!("two pages were asked for: {pages:?}");
    };
    assert!(usual.after > 0 && usual.listed.is_empty(), "{usual:?}");
    let expected = Page {
        after: 0,
        since_ms: Some(since_ms),
        listed: replies.to_vec(),
    };
    assert_eq!(*again, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_hears_of_a_reopening_late_gets_what_it_missed_and_nothing_older() {
    let dir = tempfile::tempdir().unwrap();
    let net = SimNet::new(653);
    let alice = start(dir.path(), &net, "Alice").await;
    let kim = start(dir.path(), &net, "Kim").await;
    let jimmy = start(dir.path(), &net, "Jimmy").await;
    let (jo, gail) = (SecretKey::generate(), SecretKey::generate());
    let others = [jo.public(), gail.public()];
    let talk = open_thread_by(&alice, &kim, &jimmy, &[gail.public()], &others).await;
    let (community, tomatoes) = talk;
    let jo = Member::declared(jo, community, &[&alice, &jimmy]);
    let gail = Member::declared(gail, community, &[&alice, &jimmy]);

    // Three days of talk.
    for day in 0..3 {
        for n in 0..100 {
            let who = [&jo, &gail][n % 2];
            let text = format!("Row {n} on day {day}");
            who.says(&alice, talk, None, &text, now());
        }
        pass(DAY);
    }
    hears(&jimmy, community, &[&alice]).await;
    let (_alices, alices) = Liar::spawn(&net, media(&alice).await, Lie::Watches).await;
    let (_jimmys, jimmys) = Liar::spawn(&net, media(&jimmy).await, Lie::Watches).await;
    let both = [&alices, &jimmys];
    for peer in both {
        pass(1000);
        ok(
            &kim,
            ClientRequest::CommunityContact {
                community,
                endpoint: peer.id(),
            },
        )
        .await;
        let read = reads(&kim, community, &[peer]).await;
        assert_eq!(listed(&read[0]).len(), 300);
    }
    assert_eq!(thread(&kim, community, tomatoes).await.len(), 300);

    let close = ClientRequest::CommunityThreadClose {
        community,
        post: tomatoes,
    };
    let reopen = ClientRequest::CommunityThreadReopen {
        community,
        post: tomatoes,
    };
    let kim_holds = async |reply| in_thread(&kim, community, tomatoes, reply).await;

    // Alice closes the thread, and Kim's node hears.
    ok(&alice, close.clone()).await;
    reads(&kim, community, &[&alices]).await;
    refused(
        &kim,
        say(community, tomatoes, None, "Any left?"),
        "that thread is closed",
    )
    .await;

    // She opens it again. Jo answers, and Gail answers him. Kim's node is
    // offered both, holding the closure alone: it takes neither, and
    // isn't offered them a second time.
    pass(HOUR);
    let opened = now();
    osp_proto::clock::hold_at(opened);
    ok(&alice, reopen.clone()).await;
    let run_on = |from: i64| {
        osp_proto::clock::reset();
        osp_proto::clock::start_at(from);
    };
    run_on(opened);
    pass(5 * MINUTE);
    let left = jo.says(&jimmy, talk, None, "Any left?", now());
    pass(MINUTE);
    let plenty = gail.says(&jimmy, talk, Some(left), "Plenty.", now());
    kim.take_standing_events();
    kim.take_discussion_gone().unwrap();
    let read = reads(&kim, community, &[&jimmys, &jimmys]).await;
    assert_eq!(listed(&read[0]), [left, plenty]);
    assert_eq!(listed(&read[1]), []);
    assert!(!kim_holds(left).await && !kim_holds(plenty).await);
    assert_eq!(thread(&kim, community, tomatoes).await.len(), 300);
    // Her node says why, for the simulator's judge: Jo's was dated while
    // the thread was closed, by what it knew, in the list and again as
    // what Gail's is under. Gail's waited for it, and went with it.
    let declined: Vec<ObjectId> = kim
        .take_standing_events()
        .into_iter()
        .filter_map(|line| match line.event {
            StandingEvent::Came {
                id,
                came_as: CameAs::Closed,
                ..
            } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(declined, [left, left]);
    let went = kim.take_discussion_gone().unwrap();
    let went: Vec<_> = went
        .iter()
        .map(|g| (g.kind.as_str(), g.id.clone(), g.why))
        .collect();
    assert_eq!(
        went,
        [("waiting", Some(plenty.to_string()), GoneWhy::Waited)]
    );

    // The reopening comes with Alice's lists. Her node has neither reply,
    // and Jimmy's has both. Neither lists one of the 300.
    let before = kim.take_pull_received();
    assert_eq!((before.reopened_lists, before.reopened_list_bytes), (0, 0));
    let read = reads(&kim, community, &both).await;
    let since = opened - AHEAD_MS - 1;
    read_once_more(&read[0], since, &[]);
    read_once_more(&read[1], since, &[left, plenty]);
    assert!(kim_holds(left).await && kim_holds(plenty).await);
    // As the simulator counts it: of the two pages from each peer, one
    // was read for the reopening, and the two list the two replies.
    let cost = kim.take_pull_received();
    assert_eq!((cost.discussion_lists, cost.reopened_lists), (4, 2));
    assert_eq!(cost.reopened_listed, 2);
    assert!(
        (1..cost.discussion_list_bytes).contains(&cost.reopened_list_bytes),
        "{cost:?}"
    );
    // That was once.
    for pages in reads(&kim, community, &both).await {
        assert_eq!(pages.len(), 1, "{pages:?}");
        assert!(pages[0].after > 0 && pages[0].listed.is_empty());
    }
    let cost = kim.take_pull_received();
    assert_eq!((cost.discussion_lists, cost.reopened_lists), (2, 0));

    // A day later the same again. This time Kim's node has Jo's answer
    // before it hears of either. The closure and the reopening come in
    // one page, the closure first, and the answer is dated after it.
    pass(DAY);
    ok(&alice, close.clone()).await;
    pass(HOUR);
    ok(&alice, reopen.clone()).await;
    pass(MINUTE);
    let ten = jo.says(&jimmy, talk, Some(plenty), "Ten, please.", now());
    reads(&kim, community, &[&jimmys]).await;
    assert!(kim_holds(ten).await);
    let read = reads(&kim, community, &[&alices]).await;
    assert_eq!(listed(&read[0]), []);
    assert!(!kim_holds(ten).await, "let go for the closure");
    let read = reads(&kim, community, &[&jimmys]).await;
    assert_eq!(listed(&read[0]), [ten]);
    assert!(kim_holds(ten).await);

    // Once more, with six replies to read again. Jimmy's node now lists
    // one record to a page, and a pull has ten pages, one of them for
    // each of the community's other lists.
    pass(DAY);
    ok(&alice, close.clone()).await;
    reads(&kim, community, &[&alices]).await;
    pass(HOUR);
    ok(&alice, reopen.clone()).await;
    let mut said = Vec::new();
    for n in 0..6 {
        pass(MINUTE);
        said.push(jo.says(&jimmy, talk, None, &format!("Bed {n}"), now()));
    }
    let read = reads(&kim, community, &[&jimmys, &alices]).await;
    assert_eq!(listed(&read[0]), said);
    assert!(!kim_holds(said[0]).await);
    jimmys.lists_at_most(1);
    let first = reads(&kim, community, &[&jimmys]).await.remove(0);
    let read = listed(&first);
    assert!(!read.is_empty() && read.len() < 6, "{first:?}");
    assert!(!kim_holds(said[5]).await);
    let beans = gail.says(&jimmy, talk, None, "And the beans?", now());
    let second = reads(&kim, community, &[&jimmys]).await.remove(0);
    assert_eq!(second[0].listed, [beans], "what's new comes first");
    let rest = listed(&second);
    let once: Vec<ObjectId> = read.iter().chain(&rest).copied().collect();
    let mut expected = said.clone();
    expected.insert(read.len(), beans);
    assert_eq!(once, expected, "each is listed once");
    for reply in said.iter().chain([&beans]) {
        assert!(kim_holds(*reply).await);
    }
    jimmys.lists_at_most(1000);

    // Four days of talk, a reply a day, which Kim's node hears.
    let (last, _) = reopening(&alice, community);
    let from = now();
    let mut days = Vec::new();
    for n in 1..5 {
        pass(DAY);
        days.push(jo.says(&jimmy, talk, None, &format!("Day {n}"), now()));
    }
    reads(&kim, community, &[&jimmys]).await;
    assert!(kim_holds(days[0]).await);
    // Then Gail dates a closure back to before all of them, and a
    // reopening to after the first. The other three are in again, and
    // Kim's node is listed those: nothing from before.
    let dated_back = |after: ObjectId, closed: i64, opened: i64| {
        let closure = CommunityBody::ThreadClosure(ThreadClosure {
            thread: thread_id(&community, &tomatoes),
            after: Some(after),
        });
        let closure = sign(&gail.key, Some(community), closure, closed);
        let reopening = CommunityBody::ThreadReopening(ThreadReopening {
            closure: closure.id(),
        });
        let reopening: SignedObject = sign(&gail.key, Some(community), reopening, opened);
        write(&alice, &closure);
        write(&alice, &reopening);
        reopening.id()
    };
    let opened = from + 36 * HOUR;
    let last = dated_back(last, from + 12 * HOUR, opened);
    let read = reads(&kim, community, &both).await;
    read_once_more(&read[1], opened - AHEAD_MS - 1, &days[1..]);
    assert!(!kim_holds(days[0]).await, "said while it was closed");
    for day in &days[1..] {
        assert!(kim_holds(*day).await);
    }
    // The same with a horizon between the third day and the fourth.
    let horizon = from + 84 * HOUR;
    kim.set_discussion_horizon(&community, Some(horizon));
    dated_back(last, from + 37 * HOUR, from + 38 * HOUR);
    let read = reads(&kim, community, &both).await;
    read_once_more(&read[1], horizon, &days[3..]);
    kim.set_discussion_horizon(&community, None);

    // The clock held, for the date to be exact. Alice has closed the
    // thread. Jo signs a reply ten minutes ahead of Jimmy's node, one
    // more a millisecond before that, and Gail one five minutes ahead,
    // later. Kim's node takes none of them.
    pass(DAY);
    ok(&alice, close.clone()).await;
    reads(&kim, community, &[&alices]).await;
    let dated = now() + HOUR;
    let ahead = dated + AHEAD_MS;
    osp_proto::clock::hold_at(dated - 1);
    let before = jo.says(&jimmy, talk, None, "Is it noon yet?", ahead - 1);
    osp_proto::clock::hold_at(dated);
    let at = jo.says(&jimmy, talk, None, "It's noon.", ahead);
    osp_proto::clock::hold_at(dated + 8 * MINUTE);
    let past = gail.says(&jimmy, talk, None, "Past noon.", dated + 13 * MINUTE);
    let read = reads(&kim, community, &[&jimmys]).await;
    assert_eq!(listed(&read[0]), [before, at, past]);
    assert!(!kim_holds(at).await);
    // Alice opens it again at the very date Jo signed with.
    osp_proto::clock::hold_at(ahead);
    ok(&alice, reopen.clone()).await;
    let (_, published) = reopening(&alice, community);
    assert_eq!(published, osp_proto::rfc3339_from_ms(ahead as u64));
    let read = reads(&kim, community, &both).await;
    read_once_more(&read[1], dated - 1, &[at, past]);
    assert!(kim_holds(at).await && kim_holds(past).await);
    assert!(!kim_holds(before).await, "said while it was closed");
    // Asked with the date Jimmy's node gave it, his list leaves it out.
    let ids = async |since_ms| {
        let asked = CommunityRequest::Ids {
            community,
            scope: Scope::Discussion,
            after: 0,
            epoch: String::new(),
            since_ms: Some(since_ms),
        };
        match jimmys.ask(&asked).await {
            CommunityResponse::Ids { records, .. } => {
                records.iter().map(|r| r.id).collect::<Vec<_>>()
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(ids(dated).await, [past]);
    assert_eq!(ids(dated - 1).await, [at, past]);
    assert_eq!(ids(dated - 2).await, [before, at, past]);

    // Alice's own node reads Jimmy's list to its end. She closes the
    // thread, and her node passes Jo's reply by.
    run_on(ahead);
    pass(DAY);
    let contact = ClientRequest::CommunityContact {
        community,
        endpoint: jimmys.id(),
    };
    ok(&alice, contact).await;
    reads(&alice, community, &[&jimmys]).await;
    ok(&alice, close).await;
    pass(MINUTE);
    let anyone = jo.says(&jimmy, talk, None, "Is anyone here?", now());
    let read = reads(&alice, community, &[&jimmys]).await;
    assert_eq!(listed(&read[0]), [anyone]);
    // Jo takes it back, and Gail answers with her clock five minutes
    // ahead. Alice's node reads the page with both, and passes hers by.
    // Then it asks for the delete, to note that Jo signed it, and as it
    // waits for that Alice opens the thread.
    pass(HOUR);
    let delete = CommunityBody::Delete(CommunityDelete::own(anyone));
    let delete = sign(&jo.key, Some(community), delete, now());
    write(&jimmy, &delete);
    let again = gail.says(&jimmy, talk, None, "I am.", now() + 5 * MINUTE);
    let held = jimmys.holds(delete.id());
    let opens = async {
        held.asked().await;
        assert!(jimmys.fetched().contains(&again));
        assert!(!in_thread(&alice, community, tomatoes, again).await);
        ok(&alice, reopen).await;
        held.let_go();
    };
    let peers = [&jimmys];
    let (read, ()) = tokio::join!(reads(&alice, community, &peers), opens);
    // The page is read again, from the same place. Then the list once
    // more from the reopening's date, which has nothing her node lacks.
    let [first, second, more] = &read[0][..] else {
        panic!("three pages were asked for: {:?}", read[0]);
    };
    assert_eq!(first.listed, [delete.id(), again]);
    assert_eq!(second, first);
    let (_, published) = reopening(&alice, community);
    let opened = osp_proto::parse_rfc3339_ms(&published).unwrap();
    assert_eq!(
        (more.after, more.since_ms),
        (0, Some(opened - AHEAD_MS - 1))
    );
    assert!(in_thread(&alice, community, tomatoes, again).await);
    // That last page names both again, as they came after the place it is
    // read to. They're the cursor's, which dealt with them: the delete
    // was fetched once for each of its two pages, and not a third time.
    assert_eq!(more.listed, [delete.id(), again]);
    let fetched = jimmys.fetched();
    let times = fetched.iter().filter(|id| **id == delete.id()).count();
    assert_eq!(times, 2);

    for node in [alice, kim, jimmy] {
        node.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
