//! The author's first spread (ADR 0047, amended 2026-12-13, item 4, with
//! the maintainer's decision of the same day).
//!
//! For a file the owner has just posted in a community, her node serves
//! strangers more copies at first, and fewer as the community takes over.
//! A file is in its first spread for `FIRST_SPREAD_MS` after her node first
//! published it, a time stored for each file, so neither a restart nor a
//! new post with the same file starts it again. Nothing she's told cuts it
//! short: not an announcement, a claim, a hosting notification or the
//! copies she sent. Her followers and devices are served as always.
//!
//! - **Copies.** With a per-file limit configured
//!   (`SimSettings::community_file_copies_an_hour`), none for the first 30
//!   minutes; then 64 whole copies an hour, halved every 30 minutes, never
//!   below the ordinary limit, which it is from 3 hours on. With none, as
//!   real nodes have by default, no copy count at all, for this file as for
//!   any.
//! - **A fair share of the upload,** apart from copies and with or without
//!   a limit: the files in their first spread take at most half the places
//!   for strangers' large transfers together, shared evenly among those
//!   being sent, so one new file doesn't take all of the owner's upload.

/// How long a file is in its first spread after its first post.
pub(crate) const FIRST_SPREAD_MS: i64 = 3 * HOUR_MS;
/// How long only the places limit it, with a per-file limit configured.
const OPEN_MS: i64 = 30 * MINUTE_MS;
/// The copies an hour after that, halved every `HALVED_EVERY_MS`.
const FIRST_COPIES: u64 = 64;
const HALVED_EVERY_MS: i64 = 30 * MINUTE_MS;

const MINUTE_MS: i64 = 60 * 1000;
const HOUR_MS: i64 = 60 * MINUTE_MS;

/// The whole copies of a file a node sends strangers an hour, with
/// `ordinary` the per-file limit (0 for none) and `age_ms` the time since
/// the owner first posted the file if it's her own post's: `None` for no
/// limit.
pub(crate) fn copies_an_hour(age_ms: Option<i64>, ordinary: u64) -> Option<u64> {
    if ordinary == 0 {
        return None;
    }
    let Some(age) = age_ms.map(|a| a.max(0)).filter(|a| *a < FIRST_SPREAD_MS) else {
        return Some(ordinary);
    };
    if age < OPEN_MS {
        return None;
    }
    let halvings = u32::try_from((age - OPEN_MS) / HALVED_EVERY_MS).unwrap_or(u32::MAX);
    Some(
        FIRST_COPIES
            .checked_shr(halvings)
            .unwrap_or(0)
            .max(ordinary),
    )
}

/// The places for strangers' large transfers the files in their first
/// spread may take together: half of `strangers`, rounded up.
pub(crate) fn places_for_first_spread(strangers: usize) -> usize {
    strangers.div_ceil(2)
}

/// One file's even share of `places` while `files` files in their first
/// spread are being sent, this one among them: at least one place.
pub(crate) fn share(places: usize, files: usize) -> usize {
    places.div_ceil(files.max(1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a limit of 3: none for 30 minutes, then 64, 32, 16, 8 and 4 a
    /// half hour each, then 3 from 3 hours on; an ordinary file, 3; with
    /// no limit, none whatever the age.
    #[test]
    fn the_copies_fall_from_none_to_the_ordinary_limit_in_three_hours() {
        let at = |minutes: i64| Some(minutes * MINUTE_MS);
        assert_eq!(copies_an_hour(at(0), 3), None);
        assert_eq!(copies_an_hour(at(29), 3), None);
        let by_half_hour: Vec<Option<u64>> =
            (1..=6).map(|h| copies_an_hour(at(30 * h), 3)).collect();
        assert_eq!(
            by_half_hour,
            [Some(64), Some(32), Some(16), Some(8), Some(4), Some(3)]
        );
        assert_eq!(copies_an_hour(at(179), 3), Some(4));
        assert_eq!(copies_an_hour(at(24 * 60), 3), Some(3));
        assert_eq!(copies_an_hour(None, 3), Some(3));
        // It never falls below the ordinary limit.
        assert_eq!(copies_an_hour(at(120), 10), Some(10));
        // No limit: none, at first and after.
        assert_eq!(copies_an_hour(at(0), 0), None);
        assert_eq!(copies_an_hour(at(60), 0), None);
        assert_eq!(copies_an_hour(None, 0), None);
        // A clock that went back counts as the start.
        assert_eq!(copies_an_hour(at(-5), 3), None);
    }

    /// Half the strangers' places, rounded up, shared evenly, at least one
    /// each.
    #[test]
    fn first_spreads_share_half_the_strangers_places_evenly() {
        assert_eq!(places_for_first_spread(4), 2);
        assert_eq!(places_for_first_spread(5), 3);
        assert_eq!(places_for_first_spread(1), 1);
        assert_eq!(share(6, 1), 6);
        assert_eq!(share(6, 2), 3);
        assert_eq!(share(6, 4), 2);
        assert_eq!(share(2, 5), 1);
    }
}
