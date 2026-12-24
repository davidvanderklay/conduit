//! The age limit of a profile, as in `apps/web/src/lib/ratings.ts`. The server looks the ratings of
//! titles up on TMDB.

use crate::{
    api::{Certification, Profile},
    library::Key,
    page,
    select::select,
};
use conduit_core::ratings::is_allowed;
use gpui::{App, Div, IntoElement, Window};
use std::collections::{HashMap, HashSet};

/// What a kids profile is limited to when nothing else is chosen. The server uses it too.
const KIDS_LIMIT: u8 = 10;
/// How many ratings the server looks up in one request.
pub const AT_ONCE: usize = 100;
/// A limited profile gets this many titles of each row on Home, so that not all are looked up.
pub const ROW: usize = 40;
/// The server looks up only so many new titles at once, so the rest are asked for again.
const TRIES: u8 = 6;
const LIMITS: [(u8, &str); 3] = [
    (6, "All ages (G, TV-G)"),
    (10, "Older kids (PG, TV-PG)"),
    (14, "Teens (PG-13, TV-14)"),
];

/// The ratings of the titles that the open profile came across.
#[derive(Default)]
pub struct Ratings {
    /// The oldest age it may see titles for, or `None` for all.
    limit: Option<u8>,
    /// `None` for a title without a rating.
    known: HashMap<Key, Option<String>>,
    /// Titles that the server is asked about, or soon will be again.
    asking: HashSet<Key>,
    tries: HashMap<Key, u8>,
}

/// What is left of a list for the open profile.
pub struct Shown<T> {
    pub items: Vec<T>,
    /// Some titles may still be added.
    pub checking: bool,
}

impl Ratings {
    pub fn new(profile: &Profile) -> Self {
        Self {
            limit: profile.rating_limit.flatten(),
            ..Default::default()
        }
    }

    pub fn is_limited(&self) -> bool {
        self.limit.is_some()
    }

    pub fn set_limit(&mut self, profile: &Profile) {
        self.limit = profile.rating_limit.flatten();
    }

    /// Whether a title may be shown. One without a known rating may not.
    pub fn allows(&self, key: &Key) -> bool {
        self.limit.is_none_or(|limit| {
            let rating = self.known.get(&rated(key)).and_then(Option::as_deref);
            is_allowed(limit, rating)
        })
    }

    /// Whether the server could say more about a title.
    pub fn is_unknown(&self, key: &Key) -> bool {
        let key = rated(key);
        self.limit.is_some() && can_check(&key) && !self.known.contains_key(&key)
    }

    pub fn is_asking(&self, key: &Key) -> bool {
        self.asking.contains(&rated(key))
    }

    /// The titles to ask the server about now.
    pub fn missing<'a>(&mut self, keys: impl Iterator<Item = &'a Key>) -> Vec<Key> {
        let mut missing = Vec::new();
        for key in keys {
            let tried = self.tries.get(&rated(key)).copied().unwrap_or(0);
            if self.is_unknown(key) && tried < TRIES && self.asking.insert(rated(key)) {
                missing.push(rated(key));
            }
        }
        missing
    }

    /// Takes over an answer, and returns the titles that the server could not check.
    pub fn answered(&mut self, asked: &[Key], answer: Vec<Certification>) -> Vec<Key> {
        for title in answer {
            self.known
                .insert((title.media_type, title.id), title.rating);
        }
        let mut failed = Vec::new();
        for key in asked {
            if self.known.contains_key(key) {
                self.asking.remove(key);
            } else {
                *self.tries.entry(key.clone()).or_default() += 1;
                failed.push(key.clone());
            }
        }
        failed
    }

    /// Forgets how often titles could not be checked, so that they come back after an outage.
    pub fn try_again(&mut self) {
        self.tries.clear();
    }

    /// Lets titles be asked about again.
    pub fn retry(&mut self, keys: &[Key]) {
        for key in keys {
            self.asking.remove(key);
        }
    }
}

/// Only titles with an IMDb or TMDB id can be looked up.
fn can_check((media_type, id): &Key) -> bool {
    let number = id.strip_prefix("tt").or(id.strip_prefix("tmdb:"));
    matches!(media_type.as_str(), "movie" | "series")
        && number.is_some_and(|number| {
            (1..=12).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn rated((media_type, id): &Key) -> Key {
    let media_type = if media_type == "tv" {
        "series"
    } else {
        media_type
    };
    (media_type.into(), id.clone())
}

/// Stands in for a list whose titles are all hidden, or still being checked.
pub fn notice(checking: bool) -> Div {
    if checking {
        return page::loading("Checking age ratings…");
    }
    page::message(
        "shield",
        "Nothing here fits this profile's age limit",
        "Titles rated above it, or without a known rating, are hidden.",
    )
}

/// The limit after the kids switch is changed.
pub fn limit_for_kids(is_kids: bool) -> Option<u8> {
    is_kids.then_some(KIDS_LIMIT)
}

/// What to send for a chosen limit, or `None` when there is nothing to change. A kids profile
/// without its own limit follows the default.
pub fn changed_limit(
    is_kids: bool,
    limit: Option<u8>,
    saved: Option<&Profile>,
) -> Option<Option<u8>> {
    if saved.is_some_and(|saved| saved.is_kids == is_kids && saved.rating_limit == Some(limit)) {
        return None;
    }
    Some(limit.filter(|limit| !is_kids || *limit != KIDS_LIMIT))
}

pub fn limit_description(available: bool) -> &'static str {
    if available {
        "Hides titles rated above it, and titles without a known rating."
    } else {
        "Not available on this server, because it can't look up age ratings. All titles are shown."
    }
}

pub fn limit_select(
    limit: Option<u8>,
    is_kids: bool,
    change: impl Fn(Option<u8>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let none = (!is_kids).then_some((None, "No limit"));
    let limits = LIMITS.map(|(limit, label)| (Some(limit), label));
    let options: Vec<_> = none.into_iter().chain(limits).collect();
    let chosen = options.iter().position(|(value, _)| *value == limit);
    let labels = options.iter().map(|(_, label)| (*label).into()).collect();
    select(
        "age-limit",
        labels,
        chosen.unwrap_or(0),
        false,
        move |chosen, window, cx| change(options[chosen].0, window, cx),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(media_type: &str, id: &str) -> Key {
        (media_type.into(), id.into())
    }

    fn limited(limit: Option<u8>) -> Profile {
        Profile {
            is_kids: true,
            rating_limit: Some(limit),
            ..Default::default()
        }
    }

    #[test]
    fn a_title_stays_hidden_until_its_rating_is_known() {
        let mut ratings = Ratings::new(&limited(Some(10)));
        let keys = [
            key("movie", "tt1"),
            key("movie", "tt2"),
            key("tv", "tt3"),
            key("movie", "tt4"),
            key("movie", "kitsu:1"),
        ];
        assert!(!keys.iter().any(|key| ratings.allows(key)));
        let asked = ratings.missing(keys.iter());
        assert_eq!(asked.len(), 4);
        assert_eq!(asked[2], key("series", "tt3"));
        assert!(ratings.missing(keys.iter()).is_empty(), "asked already");

        let rate = |media_type: &str, id: &str, rating: Option<&str>| Certification {
            media_type: media_type.into(),
            id: id.into(),
            rating: rating.map(Into::into),
        };
        let answer = vec![
            rate("movie", "tt1", Some("PG")),
            rate("movie", "tt2", Some("R")),
            rate("series", "tt3", Some("TV-G")),
        ];
        let failed = ratings.answered(&asked, answer);
        assert_eq!(failed, [key("movie", "tt4")]);
        let allowed: Vec<_> = keys.iter().map(|key| ratings.allows(key)).collect();
        assert_eq!(allowed, [true, false, true, false, false]);

        // The one that could not be checked is asked for again, but not forever.
        assert!(ratings.is_asking(&keys[3]));
        for _ in 1..TRIES {
            ratings.retry(&failed);
            assert_eq!(ratings.missing(keys.iter()), failed);
            ratings.answered(&failed, Vec::new());
        }
        ratings.retry(&failed);
        assert!(ratings.missing(keys.iter()).is_empty());
        ratings.try_again();
        assert_eq!(ratings.missing(keys.iter()), failed);

        ratings.set_limit(&limited(None));
        assert!(keys.iter().all(|key| ratings.allows(key)));
        assert!(ratings.missing(keys.iter()).is_empty());
    }

    #[test]
    fn a_limit_is_sent_only_when_it_changes() {
        let kids = limited(Some(10));
        assert_eq!(changed_limit(true, Some(10), Some(&kids)), None);
        assert_eq!(changed_limit(true, Some(14), Some(&kids)), Some(Some(14)));
        assert_eq!(changed_limit(false, None, Some(&kids)), Some(None));
        // A kids profile follows the default.
        assert_eq!(changed_limit(true, Some(10), None), Some(None));
    }
}
