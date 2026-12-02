//! Made-up people and the made-up directories that list them. The people
//! aren't nodes: the harness signs their profiles, posts and reshares, and a
//! directory answers greetings and pages of its list on the simulated
//! network, as `osp-crowd`'s does. Unlike that one, these lists change: each
//! person has one entry, replaced with a new sequence number each time their
//! listing changes, as a real directory's is.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex},
};

use anyhow::Result;
use iroh::{
    EndpointId, SecretKey,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use osp_proto::{
    Announce, Note, Payload, Person, SignedObject,
    framing::{read_frame_max, write_frame},
    machine::{
        ListedReshare, ListingEntry, ListingItem, MAX_LISTING_PAGE, MAX_LISTING_PAGE_BYTES,
        MachineRecord, MachineRequest, MachineResponse, OFFERS_DIRECTORY,
    },
};

use crate::month::rng::Rng;

/// What a listing holds of a person, newest first (ADR 0015, ADR 0025).
const LISTED: usize = 5;

pub fn key(rng: &mut Rng) -> SecretKey {
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&rng.next_u64().to_le_bytes());
    }
    SecretKey::from_bytes(&bytes)
}

fn date(ms: i64) -> String {
    osp_proto::rfc3339_from_ms(ms as u64)
}

/// One made-up person.
pub struct Made {
    pub name: String,
    pub key: SecretKey,
    /// Their identity as the node writes it.
    pub id: String,
    profile: SignedObject,
    posts: VecDeque<SignedObject>,
    reshares: VecDeque<ListedReshare>,
    /// Their newest post, for others to reshare.
    pub newest: Option<SignedObject>,
}

/// Everyone made up, by index.
pub struct World {
    pub rng: Rng,
    pub people: Vec<Made>,
}

impl World {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            people: Vec::new(),
        }
    }

    /// A new person, whose profile is signed as of `at_ms`.
    pub fn add(&mut self, name: &str, at_ms: i64) -> Result<usize> {
        let key = key(&mut self.rng);
        let node = key_public(&mut self.rng);
        let profile = profile(&key, name, node, true, at_ms)?;
        self.people.push(Made {
            name: name.to_string(),
            id: key.public().to_string(),
            key,
            profile,
            posts: VecDeque::new(),
            reshares: VecDeque::new(),
            newest: None,
        });
        Ok(self.people.len() - 1)
    }

    pub fn post(&mut self, p: usize, content: &str, at_ms: i64) -> Result<SignedObject> {
        let made = &mut self.people[p];
        let note = Note {
            actor: made.key.public(),
            content: content.to_string(),
            published: date(at_ms),
            attachment: vec![],
            in_reply_to: None,
        };
        let post = SignedObject::sign(&made.key, &Payload::Note(note))?;
        made.posts.push_front(post.clone());
        made.posts.truncate(LISTED);
        made.newest = Some(post.clone());
        Ok(post)
    }

    pub fn reshare(&mut self, p: usize, post: &SignedObject, at_ms: i64) -> Result<()> {
        let made = &mut self.people[p];
        let announce = Announce {
            actor: made.key.public(),
            object: post.id(),
            object_actor: post.signer(),
            published: date(at_ms),
            hosting: false,
        };
        made.reshares.push_front(ListedReshare {
            announce: SignedObject::sign(&made.key, &Payload::Announce(announce))?,
            post: post.clone(),
            hosting: false,
        });
        made.reshares.truncate(LISTED);
        Ok(())
    }

    /// Their newest profile says they may not be listed (`withdrawn_people`).
    pub fn withdraw(&mut self, p: usize, at_ms: i64) -> Result<()> {
        let node = key_public(&mut self.rng);
        let made = &mut self.people[p];
        made.profile = profile(&made.key, &made.name, node, false, at_ms)?;
        Ok(())
    }

    pub fn listing(&self, p: usize) -> ListingItem {
        let made = &self.people[p];
        ListingItem::Person {
            profile: made.profile.clone(),
            posts: made.posts.iter().cloned().collect(),
            reshares: made.reshares.iter().cloned().collect(),
        }
    }
}

fn key_public(rng: &mut Rng) -> iroh::PublicKey {
    key(rng).public()
}

fn profile(
    key: &SecretKey,
    name: &str,
    node: iroh::PublicKey,
    discoverable: bool,
    at_ms: i64,
) -> Result<SignedObject> {
    let person = Person {
        actor: key.public(),
        name: name.to_string(),
        summary: None,
        discoverable,
        nodes: vec![node],
        media_endpoints: vec![],
        icon: None,
        attachment: vec![],
        published: date(at_ms),
    };
    SignedObject::sign(key, &Payload::Person(person))
}

#[derive(Default)]
struct List {
    /// Entries by sequence number, each with its encoded length.
    by_seq: BTreeMap<u64, (ListingEntry, usize)>,
    /// Each person's current sequence number, by index in the world.
    seq_of: HashMap<usize, u64>,
    latest: u64,
    /// The furthest each reader has asked from: a reader that asks from
    /// `latest` has taken everything before it.
    asked: HashMap<EndpointId, u64>,
}

/// A made-up directory. Cloned, it's the same directory.
#[derive(Clone)]
pub struct Directory {
    pub name: &'static str,
    pub key: SecretKey,
    list: Arc<Mutex<List>>,
}

impl Directory {
    pub fn new(name: &'static str, key: SecretKey) -> Self {
        Self {
            name,
            key,
            list: Arc::default(),
        }
    }

    /// Lists `item` as person `p`'s entry, replacing the one before.
    pub fn list(&self, p: usize, item: ListingItem) {
        let mut list = self.list.lock().unwrap();
        list.latest += 1;
        let seq = list.latest;
        if let Some(old) = list.seq_of.insert(p, seq) {
            list.by_seq.remove(&old);
        }
        let entry = ListingEntry { seq, item };
        let len = serde_json::to_vec(&entry).map_or(0, |v| v.len()) + 1;
        list.by_seq.insert(seq, (entry, len));
    }

    /// Serves this page from now on in place of the list (part 2's
    /// outdated directory): its entries are kept as they are.
    pub fn freeze(&self, entries: Vec<ListingEntry>) {
        let mut list = self.list.lock().unwrap();
        list.by_seq.clear();
        list.seq_of.clear();
        for entry in entries {
            let len = serde_json::to_vec(&entry).map_or(0, |v| v.len()) + 1;
            list.latest = list.latest.max(entry.seq);
            list.by_seq.insert(entry.seq, (entry, len));
        }
    }

    pub fn latest(&self) -> u64 {
        self.list.lock().unwrap().latest
    }

    /// Whether `reader` has asked for what comes after `seq`.
    pub fn read_past(&self, reader: &EndpointId, seq: u64) -> bool {
        self.list
            .lock()
            .unwrap()
            .asked
            .get(reader)
            .is_some_and(|s| *s >= seq)
    }

    fn answer(&self, from: EndpointId, request: MachineRequest) -> Result<MachineResponse> {
        Ok(match request {
            MachineRequest::Hello { .. } => MachineResponse::Hello {
                record: MachineRecord::new(
                    &self.key,
                    vec![OFFERS_DIRECTORY.to_string()],
                    osp_proto::now_rfc3339(),
                )?,
            },
            MachineRequest::Listing { since, limit } => {
                let limit = limit.min(MAX_LISTING_PAGE) as usize;
                let mut list = self.list.lock().unwrap();
                let asked = list.asked.entry(from).or_default();
                *asked = (*asked).max(since);
                let mut bytes = 0;
                let entries = list
                    .by_seq
                    .range(since + 1..)
                    .take(limit)
                    .take_while(|(_, (_, len))| {
                        bytes += len;
                        bytes <= MAX_LISTING_PAGE_BYTES
                    })
                    .map(|(_, (e, _))| e.clone())
                    .collect();
                MachineResponse::Listing {
                    entries,
                    latest: list.latest,
                }
            }
            _ => MachineResponse::Error {
                message: "a made-up directory answers only greetings and listings".into(),
            },
        })
    }
}

impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Directory")
            .field("name", &self.name)
            .finish()
    }
}

impl ProtocolHandler for Directory {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let from = conn.remote_id();
        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let served = async {
                let request: MachineRequest = read_frame_max(&mut recv, 64 * 1024).await?;
                write_frame(&mut send, &self.answer(from, request)?).await?;
                send.finish()?;
                anyhow::Ok(())
            }
            .await;
            if let Err(e) = served {
                tracing::debug!("a directory request failed: {e:#}");
            }
        }
        Ok(())
    }
}
