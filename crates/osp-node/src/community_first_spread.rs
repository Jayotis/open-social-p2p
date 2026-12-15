//! A holder's own first spread (ADR 0047, amended 2026-12-13, item 5): a
//! variant the small worlds try, off unless
//! `SimSettings::community_holder_first_spread` turns it on. With a
//! per-file limit configured (`SimSettings::community_file_copies_an_hour`),
//! in its first hour holding a new post's file for a community, a node may
//! send up to 8 copies of it an hour, as many as the peers it told, within
//! its own places; then the ordinary limit. With no per-file limit, as real
//! nodes have, it changes nothing.
//!
//! The author's first spread (item 4) was removed on the maintainer's
//! decision of 2026-12-15, after the comparison at 100 subscribers: her
//! node serves her new posts' files as it serves any.

/// How long a holder's own first spread lasts, and its copies an hour.
pub(crate) const HOLDER_FIRST_MS: i64 = 60 * 60 * 1000;
const HOLDER_COPIES: u64 = 8;

/// What a stranger's request for a community file is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spread {
    /// The per-file limit.
    Ordinary,
    /// A new post's file, `held_ms` after this node came to hold it for a
    /// community, with the holder's variant on.
    Holder { held_ms: i64 },
}

impl Spread {
    /// The whole copies an hour, with `ordinary` the per-file limit (0
    /// for none): `None` for no limit.
    pub(crate) fn copies_an_hour(self, ordinary: u64) -> Option<u64> {
        if ordinary == 0 {
            return None;
        }
        match self {
            Spread::Holder { held_ms } if held_ms.max(0) < HOLDER_FIRST_MS => {
                Some(HOLDER_COPIES.max(ordinary))
            }
            _ => Some(ordinary),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE_MS: i64 = 60 * 1000;

    /// A holder's own first spread: 8 an hour in its first hour, never
    /// below the ordinary limit; then the ordinary limit; none with no
    /// limit.
    #[test]
    fn a_holder_sends_up_to_8_copies_in_its_first_hour() {
        let held = |minutes: i64| Spread::Holder {
            held_ms: minutes * MINUTE_MS,
        };
        assert_eq!(held(0).copies_an_hour(3), Some(8));
        assert_eq!(held(59).copies_an_hour(3), Some(8));
        assert_eq!(held(60).copies_an_hour(3), Some(3));
        assert_eq!(held(10).copies_an_hour(10), Some(10));
        assert_eq!(held(10).copies_an_hour(0), None);
        assert_eq!(Spread::Ordinary.copies_an_hour(3), Some(3));
        assert_eq!(Spread::Ordinary.copies_an_hour(0), None);
    }
}
