//! What the owner read last in her communities, kept on the phone for when
//! her node can't be reached (Doc 46, R9): the first page of Joined, and
//! that of the threads she opened most lately.
//!
//! Each is the node's own answer, whole, in a file whose date is when it was
//! read. At most [`MAX_BYTES`] are kept, and the page read longest ago goes
//! first. What she deletes, blocks or leaves goes from here at once, and
//! what others delete goes as the page is read again.

use std::{
    fs::File,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result};
use osp_proto::{CommunityId, ObjectId, rpc::ClientResponse};
use tracing::debug;

use crate::{read_json, write_bytes};

/// Most the pages take (provisional).
const MAX_BYTES: u64 = 20 << 20;
const JOINED: &str = "joined.json";

/// A page as the node gave it, and when.
#[derive(Debug, Clone)]
pub struct LastRead {
    pub answer: ClientResponse,
    pub read: SystemTime,
}

/// The pages kept in one folder.
pub struct ReadLately {
    dir: PathBuf,
    most: u64,
}

impl ReadLately {
    pub(crate) fn in_dir(dir: PathBuf) -> Self {
        Self {
            dir,
            most: MAX_BYTES,
        }
    }

    pub fn keep_joined(&self, answer: &ClientResponse) {
        self.keep(JOINED, answer);
    }

    pub fn joined(&self) -> Option<LastRead> {
        self.kept(JOINED)
    }

    /// Keeps the first page of a thread, in place of the one kept before.
    pub fn keep_thread(&self, community: &CommunityId, post: &ObjectId, answer: &ClientResponse) {
        self.keep(&thread_file(community, post), answer);
    }

    pub fn thread(&self, community: &CommunityId, post: &ObjectId) -> Option<LastRead> {
        self.kept(&thread_file(community, post))
    }

    /// Forgets every page that names `id`: a post or reply she deleted, or a
    /// community she left.
    pub fn forget_naming(&self, id: &str) -> Result<()> {
        for page in self.pages()? {
            let named = page.name.contains(id)
                || std::fs::read_to_string(self.dir.join(&page.name))
                    .map_or(true, |text| text.contains(id));
            if named {
                remove(&self.dir.join(&page.name))?;
            }
        }
        Ok(())
    }

    /// Forgets every page.
    pub fn forget(&self) -> Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).with_context(|| format!("deleting {}", self.dir.display()))
            }
            _ => Ok(()),
        }
    }

    /// Only a convenience, so a page that can't be kept is no reason not to
    /// show it.
    fn keep(&self, name: &str, answer: &ClientResponse) {
        if let Err(e) = self.write(name, answer) {
            debug!("couldn't keep what was read: {e:#}");
        }
    }

    fn write(&self, name: &str, answer: &ClientResponse) -> Result<()> {
        let path = self.dir.join(name);
        let bytes = serde_json::to_vec(answer)?;
        // A page is read again every few seconds while she looks at it, and
        // seldom differs.
        if std::fs::read(&path).is_ok_and(|kept| kept == bytes) {
            File::options()
                .append(true)
                .open(&path)?
                .set_modified(SystemTime::now())?;
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        write_bytes(&path, &bytes)?;
        self.make_room(name)
    }

    /// Lets the pages read longest ago go, down to the most that are kept.
    /// Not `newest`, just written.
    fn make_room(&self, newest: &str) -> Result<()> {
        let mut pages = self.pages()?;
        let mut total: u64 = pages.iter().map(|p| p.bytes).sum();
        pages.sort_by_key(|p| p.read);
        for page in pages.iter().filter(|p| p.name != newest) {
            if total <= self.most {
                break;
            }
            remove(&self.dir.join(&page.name))?;
            total -= page.bytes;
        }
        Ok(())
    }

    fn kept(&self, name: &str) -> Option<LastRead> {
        let path = self.dir.join(name);
        match read_json(&path) {
            Ok(answer) => Some(LastRead {
                answer: answer?,
                read: path.metadata().and_then(|m| m.modified()).ok()?,
            }),
            // From another version of the app, say.
            Err(e) => {
                debug!("what was read can't be shown: {e:#}");
                None
            }
        }
    }

    fn pages(&self) -> Result<Vec<Page>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).with_context(|| format!("reading {}", self.dir.display())),
        };
        let mut pages = Vec::new();
        for entry in entries {
            let entry = entry?;
            let about = entry.metadata()?;
            pages.push(Page {
                name: entry.file_name().to_string_lossy().into_owned(),
                bytes: about.len(),
                read: about.modified()?,
            });
        }
        Ok(pages)
    }
}

struct Page {
    name: String,
    bytes: u64,
    read: SystemTime,
}

fn thread_file(community: &CommunityId, post: &ObjectId) -> String {
    format!("{community}-{post}.json")
}

fn remove(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("deleting {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn said(words: &str) -> ClientResponse {
        ClientResponse::Error {
            message: words.into(),
        }
    }

    fn words(page: Option<LastRead>) -> Option<String> {
        match page?.answer {
            ClientResponse::Error { message } => Some(message),
            other => panic!("{other:?}"),
        }
    }

    fn community(n: u8) -> CommunityId {
        CommunityId::from_bytes([n; 32])
    }

    fn post(n: u8) -> ObjectId {
        ObjectId::from_bytes([n; 32])
    }

    /// Gives a page an older date.
    fn aged(pages: &ReadLately, name: &str, secs: u64) -> SystemTime {
        let then = SystemTime::now() - Duration::from_secs(secs);
        File::options()
            .append(true)
            .open(pages.dir.join(name))
            .unwrap()
            .set_modified(then)
            .unwrap();
        then
    }

    #[test]
    fn a_page_is_kept_with_when_it_was_read_and_the_same_one_again_is_newer() {
        let dir = tempfile::tempdir().unwrap();
        let pages = ReadLately::in_dir(dir.path().join("read"));
        assert!(pages.joined().is_none());
        pages.keep_joined(&said("first"));
        let then = aged(&pages, JOINED, 3600);
        assert_eq!(pages.joined().unwrap().read, then);
        pages.keep_joined(&said("first"));
        assert!(pages.joined().unwrap().read > then, "read again just now");
        pages.keep_joined(&said("second"));
        assert_eq!(words(pages.joined()).as_deref(), Some("second"));

        // A thread is its own in each community.
        pages.keep_thread(&community(1), &post(7), &said("in one"));
        pages.keep_thread(&community(2), &post(7), &said("in two"));
        assert_eq!(
            words(pages.thread(&community(1), &post(7))).as_deref(),
            Some("in one")
        );
        assert!(pages.thread(&community(3), &post(7)).is_none());

        pages.forget().unwrap();
        assert!(pages.joined().is_none());
        pages.forget().unwrap();
    }

    #[test]
    fn the_thread_read_longest_ago_goes_first_when_there_is_no_room() {
        let dir = tempfile::tempdir().unwrap();
        let mut pages = ReadLately::in_dir(dir.path().join("read"));
        pages.most = 2500;
        let long = "x".repeat(1000);
        for n in 1..=2 {
            pages.keep_thread(&community(1), &post(n), &said(&long));
        }
        // The first is read again, so the second is the older.
        aged(&pages, &thread_file(&community(1), &post(2)), 60);
        pages.keep_thread(&community(1), &post(3), &said(&long));
        assert!(pages.thread(&community(1), &post(1)).is_some());
        assert!(pages.thread(&community(1), &post(2)).is_none());
        assert!(pages.thread(&community(1), &post(3)).is_some());
        // One that's too large alone is kept all the same, and alone.
        pages.keep_thread(&community(1), &post(4), &said(&"x".repeat(5000)));
        assert!(pages.thread(&community(1), &post(4)).is_some());
        assert_eq!(pages.pages().unwrap().len(), 1);
    }

    #[test]
    fn what_she_deletes_or_leaves_goes_from_every_page_that_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let pages = ReadLately::in_dir(dir.path().join("read"));
        let reply = post(9);
        pages.keep_joined(&said(&format!("a post in {}", community(1))));
        pages.keep_thread(&community(1), &post(1), &said(&format!("with {reply}")));
        pages.keep_thread(&community(1), &post(2), &said("without"));
        pages.keep_thread(&community(2), &post(3), &said("elsewhere"));
        // As the node names one in an answer.
        let named = ClientResponse::Placed { placement: reply };
        pages.keep_thread(&community(2), &post(4), &named);
        pages.forget_naming(&reply.to_string()).unwrap();
        assert!(pages.thread(&community(2), &post(4)).is_none());
        assert!(pages.thread(&community(1), &post(1)).is_none());
        assert!(pages.thread(&community(1), &post(2)).is_some());
        assert!(pages.joined().is_some());
        pages.forget_naming(&community(1).to_string()).unwrap();
        assert!(pages.thread(&community(1), &post(2)).is_none());
        assert!(pages.joined().is_none());
        assert!(pages.thread(&community(2), &post(3)).is_some());
    }

    #[test]
    fn a_page_from_another_version_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let pages = ReadLately::in_dir(dir.path().join("read"));
        pages.keep_joined(&said("fine"));
        std::fs::write(pages.dir.join(JOINED), b"{\"result\": \"from_later\"}").unwrap();
        assert!(pages.joined().is_none());
    }
}
