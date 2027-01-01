//! OSP codes (ADR 0039 §4): a profile, a post, or something in a community
//! as one copyable string.
//!
//! - A profile: `osp:person/<invite code>`, the follow ticket with a prefix.
//! - A post: `osp:post/<post ID>?by=<invite code>`, the post's ID and its
//!   author's follow ticket.
//! - A community, a thread in it, or a reply (Doc 46, R6):
//!   `osp:community/<community ID>[/<post ID>[/<reply ID>]]?from=<nodes>`,
//!   with the media endpoints of up to [`MAX_CODE_NODES`] nodes that carry
//!   it, apart by commas.
//!
//! A code holds those parts and nothing else.
//! Parsing is strict: a code with parts this version doesn't know is refused,
//! with a message in plain words, rather than read in part.

use std::{fmt, str::FromStr};

use crate::{
    EndpointId,
    community::{CommunityId, MAX_CODE_NODES},
    object::ObjectId,
    ticket::FollowTicket,
};

const SCHEME: &str = "osp:";
const PERSON: &str = "person/";
const POST: &str = "post/";
const BY: &str = "by=";
const COMMUNITY: &str = "community/";
const FROM: &str = "from=";

/// Longest code `find_in` looks at. A real one is a few hundred characters;
/// this only stops a huge paste from being decoded.
const MAX_CODE_LEN: usize = 4096;

/// What's shared: a profile, a post, or something in a community.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OspCode {
    /// Someone's profile: what's needed to follow them.
    Person(FollowTicket),
    /// A post, and how to reach its author to fetch it.
    Post { id: ObjectId, by: FollowTicket },
    /// A community, and where to read it.
    Community(CommunityCode),
}

/// A community, a thread in it or a reply under that, and the nodes it can
/// be read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityCode {
    pub community: CommunityId,
    pub post: Option<ObjectId>,
    /// Only with a post: the reply in its thread.
    pub reply: Option<ObjectId>,
    /// Their media endpoints, at least one.
    pub from: Vec<EndpointId>,
}

/// Why a string isn't an OSP code, in words the app can show as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeError {
    /// Doesn't start with `osp:`.
    NotACode,
    /// `osp:` followed by a kind this version doesn't know.
    UnknownKind,
    /// The invite code part doesn't decode.
    BadInvite,
    /// The post ID part isn't 64 hex digits.
    BadPostId,
    /// A post code without `?by=`.
    MissingAuthor,
    /// The community, or the post or reply in it, isn't 64 hex digits.
    BadCommunityPart,
    /// A community code without `?from=`, or with a node in it that isn't
    /// one.
    MissingNode,
    /// Anything after the parts a code has: unknown options, a second `?`.
    ExtraParts,
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotACode => "This isn't an OSP code. OSP codes start with \"osp:\".",
            Self::UnknownKind => {
                "This OSP code is for something this version of OSP can't open. \
                 An update may open it."
            }
            Self::BadInvite => {
                "The invite code in this OSP code is damaged. \
                 Check it was copied whole, or ask for it again."
            }
            Self::BadPostId => {
                "The post ID in this OSP code is damaged. \
                 Check it was copied whole, or ask for it again."
            }
            Self::MissingAuthor => {
                "This post code doesn't say who wrote the post, so it can't be fetched. \
                 Ask for it again."
            }
            Self::BadCommunityPart => {
                "This community code is damaged. \
                 Check it was copied whole, or ask for it again."
            }
            Self::MissingNode => {
                "This community code doesn't say where to read the community. \
                 Ask for it again."
            }
            Self::ExtraParts => {
                "This OSP code has parts this version of OSP doesn't know. \
                 An update may open it."
            }
        })
    }
}

impl std::error::Error for CodeError {}

impl OspCode {
    /// The first OSP code in `text` that parses, if any: for a paste or the
    /// clipboard, where a code may come with words around it.
    pub fn find_in(text: &str) -> Option<OspCode> {
        let lower = text.to_ascii_lowercase();
        let mut from = 0;
        while let Some(at) = lower[from..].find(SCHEME) {
            let start = from + at;
            from = start + SCHEME.len();
            let token = text[start..]
                .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
                .next()
                .unwrap_or("");
            let token = token.trim_end_matches(['.', ',', ';', ':', '!', ')', ']']);
            if token.len() <= MAX_CODE_LEN
                && let Ok(code) = token.parse()
            {
                return Some(code);
            }
        }
        None
    }

    /// Whose code it is: the profile's, or the post's author. A community is
    /// nobody's.
    pub fn ticket(&self) -> Option<&FollowTicket> {
        match self {
            Self::Person(ticket) => Some(ticket),
            Self::Post { by, .. } => Some(by),
            Self::Community(_) => None,
        }
    }
}

impl fmt::Display for OspCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person(ticket) => write!(f, "{SCHEME}{PERSON}{ticket}"),
            Self::Post { id, by } => write!(f, "{SCHEME}{POST}{id}?{BY}{by}"),
            Self::Community(code) => {
                write!(f, "{SCHEME}{COMMUNITY}{}", code.community)?;
                if let Some(post) = &code.post {
                    write!(f, "/{post}")?;
                    if let Some(reply) = &code.reply {
                        write!(f, "/{reply}")?;
                    }
                }
                let from: Vec<String> = code.from.iter().map(ToString::to_string).collect();
                write!(f, "?{FROM}{}", from.join(","))
            }
        }
    }
}

impl FromStr for OspCode {
    type Err = CodeError;

    fn from_str(s: &str) -> Result<Self, CodeError> {
        let s = s.trim();
        let rest = strip_prefix_ci(s, SCHEME).ok_or(CodeError::NotACode)?;
        // Some apps turn `osp:x` into `osp://x` when they make it a link.
        let rest = rest.strip_prefix("//").unwrap_or(rest);
        if let Some(invite) = strip_prefix_ci(rest, PERSON) {
            if invite.contains(['?', '/', '#']) {
                return Err(CodeError::ExtraParts);
            }
            return parse_invite(invite).map(Self::Person);
        }
        if let Some(post) = strip_prefix_ci(rest, POST) {
            let (id, query) = post.split_once('?').ok_or(CodeError::MissingAuthor)?;
            if id.contains(['/', '#']) {
                return Err(CodeError::ExtraParts);
            }
            let id: ObjectId = id.parse().map_err(|_| CodeError::BadPostId)?;
            let invite = strip_prefix_ci(query, BY).ok_or(if query.contains('=') {
                CodeError::ExtraParts
            } else {
                CodeError::MissingAuthor
            })?;
            if invite.contains(['?', '&', '/', '#']) {
                return Err(CodeError::ExtraParts);
            }
            return Ok(Self::Post {
                id,
                by: parse_invite(invite)?,
            });
        }
        if let Some(code) = strip_prefix_ci(rest, COMMUNITY) {
            return parse_community(code).map(Self::Community);
        }
        Err(CodeError::UnknownKind)
    }
}

fn parse_community(code: &str) -> Result<CommunityCode, CodeError> {
    let (path, query) = code.split_once('?').ok_or(CodeError::MissingNode)?;
    if path.contains('#') || query.contains(['?', '&', '/', '#']) {
        return Err(CodeError::ExtraParts);
    }
    let mut parts = path.split('/');
    let damaged = |_| CodeError::BadCommunityPart;
    let community = parts.next().unwrap_or_default().parse().map_err(damaged)?;
    let post = parts.next().map(str::parse).transpose().map_err(damaged)?;
    let reply = parts.next().map(str::parse).transpose().map_err(damaged)?;
    if parts.next().is_some() {
        return Err(CodeError::ExtraParts);
    }
    let nodes = strip_prefix_ci(query, FROM).ok_or(if query.contains('=') {
        CodeError::ExtraParts
    } else {
        CodeError::MissingNode
    })?;
    let mut from: Vec<EndpointId> = Vec::new();
    for node in nodes.split(',') {
        let node = node
            .to_ascii_lowercase()
            .parse()
            .map_err(|_| CodeError::MissingNode)?;
        if !from.contains(&node) {
            from.push(node);
        }
    }
    if from.len() > MAX_CODE_NODES {
        return Err(CodeError::ExtraParts);
    }
    Ok(CommunityCode {
        community,
        post,
        reply,
        from,
    })
}

fn parse_invite(s: &str) -> Result<FollowTicket, CodeError> {
    s.parse().map_err(|_| CodeError::BadInvite)
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh_base::{EndpointAddr, SecretKey};

    /// A ticket as a node makes one: node ID and relay URL, no IP address.
    fn ticket() -> FollowTicket {
        FollowTicket {
            actor: SecretKey::generate().public(),
            node: EndpointAddr::new(SecretKey::generate().public())
                .with_relay_url("https://relay.example.org./".parse().unwrap()),
        }
    }

    fn post_id() -> ObjectId {
        ObjectId::of(b"a post")
    }

    #[test]
    fn round_trips() {
        let person = OspCode::Person(ticket());
        assert_eq!(person.to_string().parse::<OspCode>(), Ok(person.clone()));
        let post = OspCode::Post {
            id: post_id(),
            by: ticket(),
        };
        assert_eq!(post.to_string().parse::<OspCode>(), Ok(post.clone()));
        // Case, `//` and spaces around don't matter.
        let shouted = format!("  {}\n", post.to_string().to_uppercase());
        assert_eq!(shouted.parse::<OspCode>(), Ok(post.clone()));
        let slashed = post.to_string().replacen("osp:", "osp://", 1);
        assert_eq!(slashed.parse::<OspCode>(), Ok(post));
    }

    fn community(post: bool, reply: bool, nodes: usize) -> OspCode {
        OspCode::Community(CommunityCode {
            community: CommunityId::from_bytes([7; 32]),
            post: post.then(post_id),
            reply: reply.then(|| ObjectId::of(b"a reply")),
            from: (0..nodes).map(|_| SecretKey::generate().public()).collect(),
        })
    }

    #[test]
    fn a_community_a_thread_and_a_reply_round_trip() {
        for code in [
            community(false, false, 1),
            community(true, false, 2),
            community(true, true, MAX_CODE_NODES),
        ] {
            assert_eq!(code.to_string().parse::<OspCode>(), Ok(code.clone()));
            let shouted = code.to_string().to_uppercase();
            assert_eq!(shouted.parse::<OspCode>(), Ok(code.clone()));
            let link = format!("Look: https://osp2p.com/o#{code}.");
            assert_eq!(OspCode::find_in(&link), Some(code));
        }
    }

    /// A community's code holds IDs and where to read it, and is refused
    /// whole if any part isn't what it has to be.
    #[test]
    fn a_damaged_community_code_is_refused_in_plain_words() {
        let id = CommunityId::from_bytes([7; 32]);
        let (post, node) = (post_id(), SecretKey::generate().public());
        let many = vec![node.to_string(); 2].join(",");
        let too_many = (0..=MAX_CODE_NODES)
            .map(|_| SecretKey::generate().public().to_string())
            .collect::<Vec<_>>()
            .join(",");
        // The same node twice is one.
        let twice: OspCode = format!("osp:community/{id}?from={many}").parse().unwrap();
        assert_eq!(twice.to_string(), format!("osp:community/{id}?from={node}"));
        let cases = [
            (format!("osp:community/{id}"), CodeError::MissingNode),
            (format!("osp:community/{id}?"), CodeError::MissingNode),
            (format!("osp:community/{id}?from="), CodeError::MissingNode),
            (format!("osp:community/{id}?from=x"), CodeError::MissingNode),
            (
                format!("osp:community/abc?from={node}"),
                CodeError::BadCommunityPart,
            ),
            (
                format!("osp:community/{id}/abc?from={node}"),
                CodeError::BadCommunityPart,
            ),
            (
                format!("osp:community/{id}/?from={node}"),
                CodeError::BadCommunityPart,
            ),
            (
                format!("osp:community/{id}/{post}/{post}/{post}?from={node}"),
                CodeError::ExtraParts,
            ),
            (
                format!("osp:community/{id}?from={node}&x=1"),
                CodeError::ExtraParts,
            ),
            (format!("osp:community/{id}?x=1"), CodeError::ExtraParts),
            (
                format!("osp:community/{id}?from={too_many}"),
                CodeError::ExtraParts,
            ),
        ];
        for (code, want) in cases {
            assert_eq!(code.parse::<OspCode>(), Err(want), "{code}");
            assert!(want.to_string().ends_with('.'), "{want}");
        }
    }

    /// Gate (ADR 0039): a code holds only the prefix, an invite code and a
    /// post ID.
    #[test]
    fn gate_a_code_holds_only_prefix_invite_and_post_id() {
        let by = ticket();
        let id = post_id();
        assert_eq!(
            OspCode::Person(by.clone()).to_string(),
            format!("osp:person/{by}")
        );
        assert_eq!(
            OspCode::Post { id, by: by.clone() }.to_string(),
            format!("osp:post/{id}?by={by}")
        );
    }

    /// Gate (ADR 0039): a malformed code is refused with a plain message.
    #[test]
    fn gate_malformed_codes_are_refused_in_plain_words() {
        let by = ticket();
        let id = post_id();
        let cases = [
            ("", CodeError::NotACode),
            ("hello", CodeError::NotACode),
            (&by.to_string(), CodeError::NotACode),
            ("osp:", CodeError::UnknownKind),
            ("osp:group/abc", CodeError::UnknownKind),
            ("osp:person/", CodeError::BadInvite),
            ("osp:person/OSP1AAAA", CodeError::BadInvite),
            (&format!("osp:person/{by}?x=1"), CodeError::ExtraParts),
            (&format!("osp:post/{id}"), CodeError::MissingAuthor),
            (&format!("osp:post/{id}?"), CodeError::MissingAuthor),
            (&format!("osp:post/abc?by={by}"), CodeError::BadPostId),
            (&format!("osp:post/{id}?by="), CodeError::BadInvite),
            (&format!("osp:post/{id}?x=1"), CodeError::ExtraParts),
            (&format!("osp:post/{id}?by={by}&x=1"), CodeError::ExtraParts),
            (
                &format!("osp:post/{id}/more?by={by}"),
                CodeError::ExtraParts,
            ),
        ];
        for (code, want) in cases {
            assert_eq!(code.parse::<OspCode>(), Err(want), "{code}");
            let message = want.to_string();
            assert!(message.ends_with('.'), "{message}");
            assert!(!message.contains("base32") && !message.contains("hex"));
        }
    }

    #[test]
    fn finds_a_code_among_words() {
        let post = OspCode::Post {
            id: post_id(),
            by: ticket(),
        };
        let text = format!(
            "Kim shared a post on Open Social P2P. Get OSP, then open it:\n({post}).\nosp:nothing"
        );
        assert_eq!(OspCode::find_in(&text), Some(post.clone()));
        // A broken code before a good one is skipped.
        let text = format!("osp:person/OSP1AAAA and \"{post}\"");
        assert_eq!(OspCode::find_in(&text), Some(post));
        assert_eq!(OspCode::find_in("no code here, osp: nothing"), None);
    }

    /// The app shares a code as a link, `https://osp2p.com/o#<code>`, so
    /// mail and chat apps make it tappable. The code is the link's fragment,
    /// which browsers never send to the site, and reads as itself.
    #[test]
    fn finds_the_code_in_its_link() {
        let person = OspCode::Person(ticket());
        let post = OspCode::Post {
            id: post_id(),
            by: ticket(),
        };
        for code in [person, post] {
            let link = format!("https://osp2p.com/o#{code}");
            assert_eq!(OspCode::find_in(&link), Some(code.clone()));
            let shared = format!("Tap this link, or paste it into Invite and follow:\n\n{link}");
            assert_eq!(OspCode::find_in(&shared), Some(code));
        }
    }
}
