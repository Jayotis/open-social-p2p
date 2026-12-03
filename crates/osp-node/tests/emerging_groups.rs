//! Emerging groups end to end (ADR 0046 §3.3, §3.5): Alice, Jimmy and Dan
//! reshare each other's `@-gold` posts on three days, and Kim, who follows
//! them, is shown the group they make. Her answers stay on her node and
//! survive a restart, and someone she blocks is gone from it at once.
//!
//! It moves the test clock forward, so it's a test file of its own.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use osp_node::{Config, Node, SimSettings};
use osp_proto::{
    FollowTicket, ObjectId,
    rpc::{BlockTarget, ClientRequest, ClientResponse, EmergingGroup, GroupAnswer},
};

async fn start(root: &Path, name: &str, init: bool) -> Node {
    let home = root.join(name.to_lowercase());
    if init {
        Node::init(&home, &Config::local_test(name)).unwrap();
    }
    let sim = SimSettings {
        groups_every: Duration::from_millis(200),
        ..SimSettings::default()
    };
    Node::spawn_sim(&home, sim).await.unwrap()
}

async fn call(node: &Node, req: ClientRequest) -> ClientResponse {
    match node.handle(req).await {
        ClientResponse::Error { message } => panic!("request failed: {message}"),
        resp => resp,
    }
}

async fn post(node: &Node, text: &str) -> ObjectId {
    let req = ClientRequest::Post {
        content: text.into(),
        attachments: vec![],
        uploads: vec![],
        upload: None,
    };
    match call(node, req).await {
        ClientResponse::Posted { id } => id,
        other => panic!("unexpected {other:?}"),
    }
}

async fn follow(follower: &Node, followed: &Node) {
    let ClientResponse::Ticket { ticket } = call(followed, ClientRequest::Invite).await else {
        panic!("no ticket")
    };
    call(follower, ClientRequest::Follow { ticket }).await;
}

async fn identity(node: &Node) -> String {
    let ClientResponse::Ticket { ticket } = call(node, ClientRequest::Invite).await else {
        panic!("no ticket")
    };
    ticket.parse::<FollowTicket>().unwrap().actor.to_string()
}

async fn sync(node: &Node) {
    call(node, ClientRequest::Sync).await;
}

async fn groups(node: &Node, dismissed: bool) -> ClientResponse {
    call(node, ClientRequest::EmergingGroups { dismissed, page: 0 }).await
}

async fn shown(node: &Node) -> Vec<EmergingGroup> {
    let ClientResponse::EmergingGroups { groups, .. } = groups(node, false).await else {
        panic!("no groups")
    };
    groups
}

async fn answer(node: &Node, handle: u64, answer: Option<GroupAnswer>) {
    call(node, ClientRequest::AnswerGroup { handle, answer }).await;
}

#[tokio::test]
async fn kim_is_shown_the_group_her_friends_make() {
    let root = tempfile::tempdir().unwrap();
    let names = ["Alice", "Jimmy", "Dan"];
    let mut friends = Vec::new();
    for name in names {
        friends.push(start(root.path(), name, true).await);
    }
    let kim = start(root.path(), "Kim", true).await;
    for (i, x) in friends.iter().enumerate() {
        follow(&kim, x).await;
        for (j, y) in friends.iter().enumerate() {
            if i != j {
                follow(x, y).await;
            }
        }
    }

    // Three days: each posts under `@-Gold`, and reshares the others'.
    for day in 0..3 {
        for (i, f) in friends.iter().enumerate() {
            post(f, &format!("Day {day}: panning with {} @-Gold", names[i])).await;
        }
        for f in &friends {
            sync(f).await;
        }
        for f in &friends {
            let ClientResponse::Feed { items } = call(f, ClientRequest::Feed { limit: 50 }).await
            else {
                panic!("no feed")
            };
            let today = format!("Day {day}:");
            let mine = identity(f).await;
            for item in items.iter().filter(|i| {
                i.reshared_by.is_none()
                    && i.content.starts_with(&today)
                    && i.actor.to_string() != mine
            }) {
                call(
                    f,
                    ClientRequest::Reshare {
                        id: item.id,
                        host: false,
                    },
                )
                .await;
            }
        }
        sync(&kim).await;
        osp_proto::clock::advance(Duration::from_secs(86_400));
    }

    let deadline = Instant::now() + Duration::from_secs(30);
    let group = loop {
        sync(&kim).await;
        if let Some(g) = shown(&kim).await.pop() {
            break g;
        }
        assert!(Instant::now() < deadline, "no group was found");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    assert_eq!(group.tag, "Gold");
    assert_eq!(group.people, 3);
    assert_eq!(group.days, 3);
    let mut founders: Vec<&str> = group.founders.iter().map(|p| p.name.as_str()).collect();
    founders.sort();
    assert_eq!(founders, ["Alice", "Dan", "Jimmy"]);
    assert!(group.members.is_empty());
    assert_eq!(group.posts.len(), 9);
    assert!(group.posts.iter().all(|p| p.content.contains("@-Gold")));
    assert!(group.founders.iter().all(|p| p.followed));
    assert_eq!(group.answer, None);
    let handle = group.handle;
    assert!(handle < 1 << 53);

    // One group is one page: no next page, and page 1 is empty.
    let ClientResponse::EmergingGroups {
        groups: first,
        more,
        ..
    } = groups(&kim, false).await
    else {
        panic!("no groups")
    };
    assert_eq!((first.len(), more), (1, false));
    let ClientResponse::EmergingGroups {
        groups: next, more, ..
    } = call(
        &kim,
        ClientRequest::EmergingGroups {
            dismissed: false,
            page: 1,
        },
    )
    .await
    else {
        panic!("no groups")
    };
    assert!(next.is_empty() && !more);

    // Later and No hide it; taking either back shows it again.
    answer(&kim, handle, Some(GroupAnswer::Later)).await;
    assert!(shown(&kim).await.is_empty());
    answer(&kim, handle, None).await;
    assert_eq!(shown(&kim).await.len(), 1);
    answer(&kim, handle, Some(GroupAnswer::No)).await;
    assert!(shown(&kim).await.is_empty());
    let ClientResponse::EmergingGroups { dismissed, .. } = groups(&kim, true).await else {
        panic!("no dismissed list")
    };
    assert_eq!(dismissed.len(), 1);
    assert_eq!(
        (dismissed[0].tag.as_str(), dismissed[0].people),
        ("Gold", 3)
    );
    call(
        &kim,
        ClientRequest::TakeBackGroup {
            record: dismissed[0].record,
        },
    )
    .await;
    assert_eq!(shown(&kim).await[0].handle, handle);
    let resp = kim
        .handle(ClientRequest::AnswerGroup {
            handle: handle ^ 1,
            answer: None,
        })
        .await;
    assert!(matches!(resp, ClientResponse::Error { .. }), "{resp:?}");

    // Interested stays with the group through a restart and further passes.
    answer(&kim, handle, Some(GroupAnswer::Interested)).await;
    kim.shutdown().await.unwrap();
    let kim = start(root.path(), "Kim", false).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let again = shown(&kim).await;
    assert_eq!(again.len(), 1);
    assert_eq!(
        (again[0].handle, again[0].answer),
        (handle, Some(GroupAnswer::Interested))
    );

    // Blocking Dan takes him out of what she's shown at once, whether or
    // not a pass has run since.
    let dan = identity(&friends[2]).await;
    call(
        &kim,
        ClientRequest::Block {
            target: BlockTarget::Account {
                actor: dan.parse().unwrap(),
            },
        },
    )
    .await;
    for g in shown(&kim).await {
        assert!(
            g.founders
                .iter()
                .chain(&g.members)
                .all(|p| p.actor.to_string() != dan)
        );
        assert!(g.posts.iter().all(|p| p.actor.to_string() != dan));
        assert!(g.people <= 2);
    }

    kim.shutdown().await.unwrap();
    for f in friends {
        f.shutdown().await.unwrap();
    }
    osp_proto::clock::reset();
}
