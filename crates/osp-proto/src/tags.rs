//! `@-` tags (ADR 0046 §3.1): a post's community interests, read from its
//! signed text. `@-gold` says a post belongs to a community about gold
//! before any such community exists. A tag isn't a community ID, a
//! membership or a placement.
//!
//! A tag starts at the start of the text, or after whitespace or an opening
//! bracket or quote, so `alice@-gold` and a link's `/@-gold` aren't tags. Its
//! name is letters, marks and digits, with single hyphens between them; it
//! ends at the first other character, and a trailing hyphen isn't part of
//! it. The key, what matching uses, is the name uppercased, then lowercased,
//! then in NFC: `@-Gold` and `@-gold` are one tag, so are `Straße` and
//! `STRASSE`, a precomposed `é` and `e` with a combining accent are one,
//! and lookalikes from different scripts stay apart. A key longer than [`MAX_TAG_CHARS`] isn't a tag at all.

use icu_normalizer::ComposingNormalizerBorrowed;
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup},
};

/// Longest key, in characters.
pub const MAX_TAG_CHARS: usize = 64;

/// Most different tags read from one post; any after them are ignored.
pub const MAX_TAGS_PER_POST: usize = 16;

/// What a tag starts with.
const PREFIX: &str = "@-";

/// Besides whitespace, what a tag may follow.
const OPENERS: &[char] = &['(', '[', '{', '"', '\'', '“', '‘', '«'];

/// One tag of a post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// What matching uses: the name uppercased, lowercased, then in NFC.
    pub key: String,
    /// The name as the author wrote it, the first time in the post, without
    /// `@-`.
    pub shown: String,
}

/// The different tags in `text`, in the order they first appear, at most
/// [`MAX_TAGS_PER_POST`].
pub fn tags(text: &str) -> Vec<Tag> {
    let mut found: Vec<Tag> = Vec::new();
    let mut rest = 0;
    while let Some(at) = text[rest..].find(PREFIX).map(|i| rest + i) {
        rest = at + PREFIX.len();
        let starts = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || OPENERS.contains(&c));
        if !starts {
            continue;
        }
        let name = name_at(&text[rest..]);
        if name.is_empty() {
            continue;
        }
        rest += name.len();
        let Some(key) = key_of(name) else {
            continue;
        };
        if found.iter().any(|t| t.key == key) {
            continue;
        }
        found.push(Tag {
            key,
            shown: name.to_string(),
        });
        if found.len() == MAX_TAGS_PER_POST {
            break;
        }
    }
    found
}

/// The key for a tag's name, or none if it's no tag: empty, holding
/// something other than letters, marks, digits and single inner hyphens, or
/// longer than [`MAX_TAG_CHARS`] once made a key. For names typed to look
/// a tag up, as well as for tags read from posts.
pub fn key_of(name: &str) -> Option<String> {
    if name.is_empty() || name_at(name).len() != name.len() {
        return None;
    }
    // Upper then lower, so letters with one capital and two small forms
    // meet: σοφοσ and ΣΟΦΟΣ are both σοφος, Straße and STRASSE both strasse.
    let key = ComposingNormalizerBorrowed::new_nfc()
        .normalize(&name.to_uppercase().to_lowercase())
        .into_owned();
    (key.chars().count() <= MAX_TAG_CHARS).then_some(key)
}

/// The longest name at the start of `s`: runs of letters, marks and digits,
/// joined by single hyphens.
fn name_at(s: &str) -> &str {
    let mut end = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if in_name(c) {
            end = i + c.len_utf8();
        } else if c == '-' && end == i && end > 0 {
            // A hyphen counts only between two parts of the name.
            match chars.peek() {
                Some(&(_, next)) if in_name(next) => {}
                _ => break,
            }
        } else {
            break;
        }
    }
    &s[..end]
}

/// Letters, marks and digits (Unicode general categories L, M and N).
fn in_name(c: char) -> bool {
    let gc: GeneralCategory = CodePointMapData::<GeneralCategory>::new().get(c);
    GeneralCategoryGroup::Letter.contains(gc)
        || GeneralCategoryGroup::Mark.contains(gc)
        || GeneralCategoryGroup::Number.contains(gc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<String> {
        tags(text).into_iter().map(|t| t.key).collect()
    }

    #[test]
    fn case_is_one_tag_and_the_spelling_is_kept() {
        let found = tags("Panning today @-Gold, and more @-gold tomorrow");
        assert_eq!(
            found,
            vec![Tag {
                key: "gold".into(),
                shown: "Gold".into()
            }]
        );
        assert_eq!(keys("@-GOLD-Prospecting"), ["gold-prospecting"]);
    }

    #[test]
    fn letters_with_two_small_forms_meet() {
        // Greek sigma: a final ς, or a plain σ typed at the end.
        assert_eq!(keys("@-ΣΟΦΟΣ"), ["σοφος"]);
        assert_eq!(keys("@-σοφοσ"), ["σοφος"]);
        assert_eq!(keys("@-σοφος"), ["σοφος"]);
        // German sharp s.
        assert_eq!(keys("@-Straße"), ["strasse"]);
        assert_eq!(keys("@-STRASSE"), ["strasse"]);
        // Turkish dotless ı folds into i.
        assert_eq!(keys("@-ılık"), keys("@-ilik"));
        // The bound is on the key: ß becomes two characters.
        assert!(keys(&format!("@-{}", "ß".repeat(33))).is_empty());
    }

    #[test]
    fn composed_and_decomposed_are_one_tag() {
        let composed = "@-caf\u{e9}";
        let decomposed = "@-cafe\u{301}";
        assert_eq!(keys(composed), keys(decomposed));
        assert_eq!(keys(composed), ["caf\u{e9}"]);
    }

    #[test]
    fn international_names() {
        assert_eq!(keys("@-日本語 を話す"), ["日本語"]);
        assert_eq!(keys("@-ذهب"), ["ذهب"]);
        assert_eq!(keys("@-हिन्दी"), ["हिन्दी"], "marks are part of a name");
        assert_eq!(keys("@-ΣΟΦΙΑ"), ["σοφια"]);
    }

    #[test]
    fn lookalikes_stay_apart() {
        // Latin a, then Cyrillic а.
        let latin = keys("@-gald");
        let cyrillic = keys("@-g\u{430}ld");
        assert_eq!(latin.len(), 1);
        assert_eq!(cyrillic.len(), 1);
        assert_ne!(latin, cyrillic);
        // Full-width letters are their own tag too (NFC, not NFKC).
        assert_ne!(keys("@-ｇｏｌｄ"), keys("@-gold"));
    }

    #[test]
    fn where_a_tag_starts() {
        assert_eq!(keys("@-gold"), ["gold"]);
        assert_eq!(keys("see (@-gold) and [@-silver]"), ["gold", "silver"]);
        assert_eq!(keys("“@-gold” '@-tin' «@-iron»"), ["gold", "tin", "iron"]);
        assert_eq!(keys("line\n@-gold"), ["gold"]);
        assert!(keys("alice@-gold").is_empty());
        assert!(keys("https://example.org/@-gold").is_empty());
        assert!(keys("x-@-gold").is_empty());
        assert!(keys("@-@-gold").is_empty());
    }

    #[test]
    fn hyphens_and_where_a_name_ends() {
        assert_eq!(keys("@-gold-prospecting!"), ["gold-prospecting"]);
        assert_eq!(keys("@-gold-."), ["gold"]);
        assert_eq!(keys("@-gold--x"), ["gold"]);
        assert_eq!(keys("@-gold_x @-tin.x"), ["gold", "tin"]);
        assert_eq!(keys("@-gold's"), ["gold"]);
        assert_eq!(keys("@-49ers"), ["49ers"]);
        assert!(keys("@- gold").is_empty());
        assert!(keys("@--gold").is_empty());
        assert!(keys("@-").is_empty());
    }

    #[test]
    fn other_marks_are_plain_text() {
        assert!(keys("#gold @alice @gold").is_empty());
    }

    #[test]
    fn the_length_bound() {
        let at = "a".repeat(MAX_TAG_CHARS);
        let over = "a".repeat(MAX_TAG_CHARS + 1);
        assert_eq!(keys(&format!("@-{at}")), std::slice::from_ref(&at));
        // Not cut short: no tag at all, and what follows still counts.
        assert_eq!(keys(&format!("@-{over} @-gold")), ["gold"]);
        // Characters, not bytes.
        let wide = "日".repeat(MAX_TAG_CHARS);
        assert_eq!(keys(&format!("@-{wide}")), [wide]);
    }

    #[test]
    fn the_count_bound() {
        let text: Vec<String> = (0..20).map(|i| format!("@-t{i}")).collect();
        let found = keys(&text.join(" "));
        assert_eq!(found.len(), MAX_TAGS_PER_POST);
        assert_eq!(found[0], "t0");
        assert_eq!(found[15], "t15");
        // Repeats don't use up the count.
        let repeated = format!("{} @-last", "@-gold ".repeat(30));
        assert_eq!(keys(&repeated), ["gold", "last"]);
    }

    #[test]
    fn key_of_a_typed_name() {
        assert_eq!(key_of("Gold").as_deref(), Some("gold"));
        assert_eq!(
            key_of("gold-prospecting").as_deref(),
            Some("gold-prospecting")
        );
        assert_eq!(key_of("gold-"), None);
        assert_eq!(key_of("go ld"), None);
        assert_eq!(key_of(""), None);
    }
}
