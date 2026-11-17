//! How a rule matches a piece of text: a word contained, or a regular expression, either way
//! negated, with the compiled patterns cached because rules are read on every corpse's items.

use serde::{Deserialize, Serialize};

/// How a piece of text is matched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextOp {
    /// Contains it, ignoring case. What most rules want.
    #[default]
    Has,
    /// Does not contain it: "armour, but not Covenant" without a lookahead.
    HasNot,
    /// Matches this regular expression.
    Like,
    /// Does not match it.
    Unlike,
}

impl TextOp {
    pub const ALL: [TextOp; 4] = [TextOp::Has, TextOp::HasNot, TextOp::Like, TextOp::Unlike];

    pub fn word(self) -> &'static str {
        match self {
            TextOp::Has => "contains",
            TextOp::HasNot => "does not contain",
            TextOp::Like => "matches",
            TextOp::Unlike => "does not match",
        }
    }

    /// Whether it is a regular expression rather than a plain word.
    pub fn is_regex(self) -> bool {
        matches!(self, TextOp::Like | TextOp::Unlike)
    }

    /// Whether `text` answers this test against `pattern`.
    /// A pattern that will not compile matches nothing: a rule with a typo takes no loot, not all.
    pub fn holds(self, text: &str, pattern: &str) -> bool {
        match self {
            TextOp::Has => contains_fold(text, pattern),
            TextOp::HasNot => !contains_fold(text, pattern),
            TextOp::Like => regex_for(pattern).is_some_and(|r| r.is_match(text)),
            TextOp::Unlike => !regex_for(pattern).is_some_and(|r| r.is_match(text)),
        }
    }
}

pub(crate) fn contains_fold(text: &str, needle: &str) -> bool {
    let needle = needle.trim();
    !needle.is_empty() && text.to_lowercase().contains(&needle.to_lowercase())
}

/// The compiled pattern, cached because rules are read on every item of every corpse.
fn regex_for(pattern: &str) -> Option<regex::Regex> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, Option<regex::Regex>>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().ok()?;
    cache
        .entry(pattern.to_string())
        .or_insert_with(|| {
            regex::RegexBuilder::new(pattern)
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()
                .map_err(|e| tracing::warn!("loot rule: {pattern:?} is not a pattern: {e}"))
                .ok()
        })
        .clone()
}

/// Why a pattern will not compile, for the editor to say before the rule ever runs.
pub fn pattern_error(pattern: &str) -> Option<String> {
    regex::Regex::new(pattern).err().map(|e| e.to_string())
}
