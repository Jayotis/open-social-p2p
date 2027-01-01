//! What an emoji reply may hold (ADR 0049, 6.2; change 15): a fixed table
//! of characters, read the same on every node, so it changes only with
//! the protocol.
//!
//! Kim subscribed today and no member's node has vouched for hers. She
//! may answer with emoji, and with nothing else. A reply with no basis is
//! taken only if [`emoji_only`] says so of its text:
//!
//! - every character is in the table: Unicode's pictographs, skin tones,
//!   flag letters, the two characters that join compound emoji, a space
//!   or a line break;
//! - or it's part of one of fifteen sequences that need other characters
//!   and are allowed only whole: the twelve keycaps, a digit, `#` or `*`
//!   in a box, and the three flags Unicode builds from tag characters;
//! - and at least one of them is something to see.
//!
//! So families, professions, skin tones and flags pass as they're typed,
//! and a letter, a digit or any other kind of space doesn't. There's no
//! list of approved emoji. The check bounds what a newcomer can send; it
//! doesn't judge what a row of symbols means.

/// Largest text of an emoji reply, in bytes (provisional).
pub const MAX_EMOJI_BYTES: usize = 128;

/// Unicode's `Extended_Pictographic` property in its Emoji 15.1 data
/// (`emoji-data.txt`, 2023-02-01), neighbouring ranges joined: 78 ranges
/// and 3,537 code points. It includes the places Unicode has reserved for
/// future emoji, and nothing in ASCII.
const PICTOGRAPHS: [(u32, u32); 78] = [
    (0x00A9, 0x00A9),
    (0x00AE, 0x00AE),
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2122, 0x2122),
    (0x2139, 0x2139),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x231A, 0x231B),
    (0x2328, 0x2328),
    (0x2388, 0x2388),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23F3),
    (0x23F8, 0x23FA),
    (0x24C2, 0x24C2),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x25FB, 0x25FE),
    (0x2600, 0x2605),
    (0x2607, 0x2612),
    (0x2614, 0x2685),
    (0x2690, 0x2705),
    (0x2708, 0x2712),
    (0x2714, 0x2714),
    (0x2716, 0x2716),
    (0x271D, 0x271D),
    (0x2721, 0x2721),
    (0x2728, 0x2728),
    (0x2733, 0x2734),
    (0x2744, 0x2744),
    (0x2747, 0x2747),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2763, 0x2767),
    (0x2795, 0x2797),
    (0x27A1, 0x27A1),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2934, 0x2935),
    (0x2B05, 0x2B07),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
    (0x1F000, 0x1F0FF),
    (0x1F10D, 0x1F10F),
    (0x1F12F, 0x1F12F),
    (0x1F16C, 0x1F171),
    (0x1F17E, 0x1F17F),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1AD, 0x1F1E5),
    (0x1F201, 0x1F20F),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F23A),
    (0x1F23C, 0x1F23F),
    (0x1F249, 0x1F3FA),
    (0x1F400, 0x1F53D),
    (0x1F546, 0x1F64F),
    (0x1F680, 0x1F6FF),
    (0x1F774, 0x1F77F),
    (0x1F7D5, 0x1F7FF),
    (0x1F80C, 0x1F80F),
    (0x1F848, 0x1F84F),
    (0x1F85A, 0x1F85F),
    (0x1F888, 0x1F88F),
    (0x1F8AE, 0x1F8FF),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1FAFF),
    (0x1FC00, 0x1FFFD),
];

/// The skin tones, which follow a person or a hand.
const SKIN_TONES: (u32, u32) = (0x1F3FB, 0x1F3FF);
/// The letters flags are made of, two a flag.
const FLAG_LETTERS: (u32, u32) = (0x1F1E6, 0x1F1FF);
/// Joins emoji into one: a family, a profession.
const JOINER: char = '\u{200D}';
/// Asks for a character to be drawn as an emoji.
const AS_EMOJI: char = '\u{FE0F}';
/// The box of a keycap, after its digit, `#` or `*`.
const KEYCAP: char = '\u{20E3}';
/// The black flag that the three flags made of tag characters begin with.
const TAG_FLAG: char = '\u{1F3F4}';
/// Those three flags' tags, as the ASCII they stand for: England, Scotland
/// and Wales. Each is followed by the tag that ends the sequence.
const TAG_FLAGS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];
/// Where the tag characters sit: a tag is its ASCII character plus this.
const TAG_BASE: u32 = 0xE0000;
const TAG_END: char = '\u{E007F}';

fn within(c: char, (from, to): (u32, u32)) -> bool {
    (from..=to).contains(&(c as u32))
}

fn pictograph(c: char) -> bool {
    let c = c as u32;
    PICTOGRAPHS
        .binary_search_by(|(from, to)| {
            if c < *from {
                std::cmp::Ordering::Greater
            } else if c > *to {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// How many characters at the start of `rest` are one of the fifteen
/// sequences allowed only whole, if they are one.
fn whole_sequence(rest: &[char]) -> Option<usize> {
    match rest {
        // A keycap, with or without the mark that asks for an emoji.
        [base, AS_EMOJI, KEYCAP, ..] if keycap_base(*base) => Some(3),
        [base, KEYCAP, ..] if keycap_base(*base) => Some(2),
        [TAG_FLAG, tags @ ..] => TAG_FLAGS.iter().find_map(|flag| {
            let n = flag.len();
            (tags.len() > n
                && tags[n] == TAG_END
                && flag
                    .chars()
                    .zip(tags)
                    .all(|(a, t)| *t as u32 == TAG_BASE + a as u32))
            .then_some(n + 2)
        }),
        _ => None,
    }
}

fn keycap_base(c: char) -> bool {
    c.is_ascii_digit() || c == '#' || c == '*'
}

/// Whether `text` is emoji and ordinary spacing and nothing else, with
/// something to see in it. Its length is the caller's to check
/// ([`MAX_EMOJI_BYTES`]).
pub fn emoji_only(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut seen = false;
    let mut at = 0;
    while at < chars.len() {
        if let Some(n) = whole_sequence(&chars[at..]) {
            seen = true;
            at += n;
            continue;
        }
        let c = chars[at];
        if pictograph(c) || within(c, SKIN_TONES) || within(c, FLAG_LETTERS) {
            seen = true;
        } else if !(c == JOINER || c == AS_EMOJI || c == ' ' || c == '\n') {
            return false;
        }
        at += 1;
    }
    seen
}

/// How many characters at the start of `rest` are one emoji as it's typed,
/// if they begin with one: a sequence allowed only whole, a flag of two
/// letters, or a pictograph with its skin tone and whatever is joined to it.
fn first_emoji(rest: &[char]) -> Option<usize> {
    if let Some(n) = whole_sequence(rest) {
        return Some(n);
    }
    if let [a, b, ..] = rest
        && within(*a, FLAG_LETTERS)
        && within(*b, FLAG_LETTERS)
    {
        return Some(2);
    }
    let base = |c: &char| pictograph(*c) || within(*c, SKIN_TONES);
    let mut at = 0;
    loop {
        if !rest.get(at).is_some_and(base) {
            return None;
        }
        at += 1;
        while rest
            .get(at)
            .is_some_and(|c| *c == AS_EMOJI || within(*c, SKIN_TONES))
        {
            at += 1;
        }
        if rest.get(at) != Some(&JOINER) {
            return Some(at);
        }
        at += 1;
    }
}

/// Whether `text` is one emoji and nothing else, spacing around it aside. A
/// reply that is, and that nothing answers, is drawn as a reaction on what
/// it answers (ADR 0049, 6.2). It changes only how a reply is shown, never
/// whether it's taken.
pub fn single_emoji(text: &str) -> bool {
    let chars: Vec<char> = text.trim_matches([' ', '\n']).chars().collect();
    first_emoji(&chars) == Some(chars.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unicode's own list for Emoji 15.1, one sequence a line.
    const UNICODE_TEST: &str = include_str!("emoji_test_15_1.txt");

    fn unicode_test() -> Vec<String> {
        UNICODE_TEST
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                l.split(' ')
                    .map(|cp| char::from_u32(u32::from_str_radix(cp, 16).unwrap()).unwrap())
                    .collect()
            })
            .collect()
    }

    /// ADR 0049, 6.2: every emoji in Unicode's test list is taken, alone
    /// and with spaces and line breaks between them, and the longest fits
    /// an emoji reply many times over.
    #[test]
    fn every_emoji_in_unicodes_test_list_is_taken() {
        let all = unicode_test();
        assert_eq!(all.len(), 5_034);
        for e in &all {
            assert!(emoji_only(e), "{e:?} wasn't taken");
            assert!(emoji_only(&format!("{e} {e}\n{e}")), "{e:?} with spacing");
        }
        let longest = all.iter().map(String::len).max().unwrap();
        assert_eq!(longest, 35);
        assert!(3 * longest <= MAX_EMOJI_BYTES);
    }

    /// Each of them is one emoji, with spacing around it too, and two of
    /// them aren't. So a reply that's one is drawn as a reaction whatever
    /// emoji it is (ADR 0049, 6.2).
    #[test]
    fn every_emoji_in_unicodes_test_list_is_one_and_two_of_them_arent() {
        for e in unicode_test() {
            assert!(single_emoji(&e), "{e:?} isn't one");
            assert!(single_emoji(&format!(" {e}\n")), "{e:?} with spacing");
            assert!(!single_emoji(&format!("{e}👍")), "{e:?} and another");
            assert!(!single_emoji(&format!("{e} {e}")), "{e:?} twice");
        }
    }

    /// Nothing else is: words, loose joiners, half a flag, and an emoji
    /// that's joined to nothing.
    #[test]
    fn what_isnt_one_emoji() {
        for text in [
            "",
            " ",
            "ok",
            "👍 ok",
            "1",
            "\u{1F1E9}",
            "\u{1F1E9}\u{1F1EA}\u{1F1E9}",
            "\u{200D}👍",
            "👍\u{200D}",
            "👨\u{200D}ok",
        ] {
            assert!(!single_emoji(text), "{text:?}");
        }
    }

    /// The table is in order and its ranges don't touch, which the search
    /// leans on, and it's the size Unicode's data gives.
    #[test]
    fn the_table_is_ordered_and_is_unicodes_size() {
        for pair in PICTOGRAPHS.windows(2) {
            assert!(pair[0].0 <= pair[0].1 && pair[0].1 + 1 < pair[1].0);
        }
        let points: u32 = PICTOGRAPHS.iter().map(|(a, b)| b - a + 1).sum();
        assert_eq!(points, 3_537);
        assert!(PICTOGRAPHS[0].0 > 0x7F, "nothing in ASCII");
    }

    /// A letter, a digit, a sign or another kind of space isn't emoji,
    /// alone or among emoji.
    #[test]
    fn letters_digits_and_other_spaces_arent_taken() {
        for text in [
            "a", "A", "é", "я", "中", "1", "#", "*", "!", "?", ".", "-", "\t", "\r\n", "\u{A0}",
            "\u{2003}", "\u{200B}", "\u{202E}", "\u{FEFF}",
        ] {
            assert!(!emoji_only(text), "{text:?} was taken");
            assert!(!emoji_only(&format!("👍{text}")), "{text:?} after an emoji");
            assert!(
                !emoji_only(&format!("{text}👍")),
                "{text:?} before an emoji"
            );
        }
        assert!(!emoji_only("👍 ok"));
        assert!(!emoji_only("see 👀"));
    }

    /// Spacing alone, or the joining characters alone, is nothing to see.
    #[test]
    fn spacing_alone_isnt_taken() {
        for text in [
            "",
            " ",
            "\n",
            " \n ",
            "\u{200D}",
            "\u{FE0F}",
            " \u{200D}\u{FE0F}\n",
        ] {
            assert!(!emoji_only(text), "{text:?} was taken");
        }
        assert!(emoji_only(" 👍\n"));
    }

    /// The fifteen sequences pass only whole: a digit needs its box, a
    /// box its digit, and tag characters spell one of the three flags and
    /// end.
    #[test]
    fn keycaps_and_tag_flags_pass_only_whole() {
        for whole in [
            "1\u{FE0F}\u{20E3}",
            "1\u{20E3}",
            "#\u{FE0F}\u{20E3}",
            "*\u{20E3}",
        ] {
            assert!(emoji_only(whole), "{whole:?}");
        }
        for part in [
            "1\u{FE0F}",
            "\u{20E3}",
            "\u{FE0F}\u{20E3}",
            "a\u{20E3}",
            "12\u{20E3}",
        ] {
            assert!(!emoji_only(part), "{part:?} was taken");
        }
        let tags = |s: &str| -> String {
            s.chars()
                .map(|c| char::from_u32(TAG_BASE + c as u32).unwrap())
                .collect()
        };
        for flag in TAG_FLAGS {
            assert!(emoji_only(&format!("\u{1F3F4}{}\u{E007F}", tags(flag))));
        }
        // Texas, which Unicode's data doesn't list; a flag with no end;
        // tags with no flag; a word in tags after a flag that ended.
        for loose in [
            format!("\u{1F3F4}{}\u{E007F}", tags("ustx")),
            format!("\u{1F3F4}{}", tags("gbeng")),
            format!("{}\u{E007F}", tags("gbeng")),
            format!("\u{1F3F4}{}\u{E007F}{}", tags("gbeng"), tags("hello")),
            format!("👍{}", tags("hello")),
        ] {
            assert!(!emoji_only(&loose), "{loose:?} was taken");
        }
        // The black flag by itself is a pictograph.
        assert!(emoji_only("\u{1F3F4}"));
    }
}
