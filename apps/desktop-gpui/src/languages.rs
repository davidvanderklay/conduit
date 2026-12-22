//! Automatic audio and subtitle choice, remembered per title. Follows
//! `title-playback.ts`, `subtitle-selection.ts` and `track-preference.ts`.

use crate::store;
use conduit_core::language::track_language_code;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Stored for a title watched without subtitles. It names no language, so the
/// automatic choice turns subtitles off.
const SUBTITLES_OFF: &str = "none";
const TITLES: &str = "titles.json";
const TITLE_LIMIT: usize = 500;

/// Languages to look for, best first.
#[derive(Debug, Clone, PartialEq)]
pub struct Languages {
    pub audio: String,
    pub subtitles: String,
    pub second_subtitles: Option<String>,
    /// Only pick forced tracks, such as signs and foreign dialogue.
    pub forced_only: bool,
}

impl Languages {
    /// The title's own languages go first, and the usual subtitle language
    /// becomes the fallback. "Off" has no fallback.
    fn for_title(self, title: &Choices) -> Self {
        let second_subtitles = match title.subtitles.as_deref() {
            None => self.second_subtitles,
            Some(SUBTITLES_OFF) => None,
            Some(_) => Some(self.subtitles.clone()),
        };
        Self {
            audio: title.audio.clone().unwrap_or(self.audio),
            second_subtitles,
            forced_only: self.forced_only && title.subtitles.is_none(),
            subtitles: title.subtitles.clone().unwrap_or(self.subtitles),
        }
    }
}

/// What was last picked by hand for one title.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Choices {
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitles: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle_delay_ms: Option<i64>,
}

impl Choices {
    /// Remembers nothing when the track's language is unknown.
    pub fn audio(language: Option<&str>, title: Option<&str>) -> Self {
        Self {
            audio: track_language_code(language, title),
            ..Self::default()
        }
    }

    pub fn subtitles(language: Option<&str>, title: Option<&str>) -> Self {
        Self {
            subtitles: track_language_code(language, title),
            ..Self::default()
        }
    }

    pub fn subtitles_off() -> Self {
        Self {
            subtitles: Some(SUBTITLES_OFF.into()),
            ..Self::default()
        }
    }

    /// In milliseconds. Positive values show subtitles later.
    pub fn delay(delay: i64) -> Self {
        Self {
            subtitle_delay_ms: Some(delay),
            ..Self::default()
        }
    }
}

/// Newest last.
#[derive(Default, Serialize, Deserialize)]
struct Titles(Vec<(String, Choices)>);

static REMEMBERED: LazyLock<Mutex<Titles>> =
    LazyLock::new(|| Mutex::new(store::read(TITLES).unwrap_or_default()));

impl Titles {
    fn get(&self, key: &str) -> Choices {
        let entry = self.0.iter().find(|(name, _)| name == key);
        entry
            .map(|(_, choices)| choices.clone())
            .unwrap_or_default()
    }

    fn remember(&mut self, key: &str, choice: Choices) {
        let current = self.get(key);
        self.0.retain(|(name, _)| name != key);
        let merged = Choices {
            audio: choice.audio.or(current.audio),
            subtitles: choice.subtitles.or(current.subtitles),
            subtitle_delay_ms: choice.subtitle_delay_ms.or(current.subtitle_delay_ms),
        };
        self.0.push((key.to_owned(), merged));
        let extra = self.0.len().saturating_sub(TITLE_LIMIT);
        self.0.drain(..extra);
    }
}

/// `key` names a profile and a title.
pub fn for_title(preferences: Languages, key: Option<&str>) -> Languages {
    match key {
        Some(key) => preferences.for_title(&REMEMBERED.lock().get(key)),
        None => preferences,
    }
}

/// The delay in milliseconds that was set for a title.
pub fn subtitle_delay(key: &str) -> i64 {
    let choices = REMEMBERED.lock().get(key);
    choices.subtitle_delay_ms.unwrap_or_default()
}

pub fn remember(key: &str, choice: Choices) {
    if choice != Choices::default() {
        REMEMBERED.lock().remember(key, choice);
    }
}

/// Writes what `remember` changed. Call this off the UI thread.
pub fn save() {
    static WRITING: Mutex<()> = Mutex::new(());
    // The last call to get here writes the newest state.
    let _writing = WRITING.lock();
    let titles = serde_json::to_value(&*REMEMBERED.lock());
    if let Err(error) = titles
        .map_err(Into::into)
        .and_then(|titles| store::write(TITLES, &titles))
    {
        eprintln!("could not save the title's languages: {error:#}");
    }
}

pub fn matches(preferred: &str, language: Option<&str>, title: Option<&str>) -> bool {
    let code = track_language_code(Some(preferred), None);
    code.is_some() && track_language_code(language, title) == code
}

#[derive(Debug, Clone)]
pub struct Candidate<T> {
    pub track: T,
    pub language: Option<String>,
    pub title: Option<String>,
    pub embedded: bool,
    pub forced: bool,
}

/// The container's flag, or a title that says so.
fn is_forced(flag: bool, title: Option<&str>) -> bool {
    let title = title
        .unwrap_or_default()
        .to_lowercase()
        .replace('&', " and ");
    let words: Vec<_> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    flag || words.contains(&"forced")
        || words
            .windows(3)
            .any(|words| words == ["signs", "and", "songs"])
}

#[derive(Debug, PartialEq)]
pub enum Pick<T> {
    /// Add-ons may still offer something better.
    Wait,
    Off,
    Track(T),
}

/// Chooses a subtitle. Embedded tracks go before add-ons within a language.
pub fn preferred_subtitle<T>(
    mut candidates: Vec<Candidate<T>>,
    languages: &Languages,
    addons_ready: bool,
) -> Pick<T> {
    if languages.forced_only {
        candidates.retain(|track| is_forced(track.forced, track.title.as_deref()));
    }
    let find = |candidates: &[Candidate<T>], language: &str, embedded: bool| {
        candidates.iter().position(|track| {
            (track.embedded || !embedded)
                && matches(language, track.language.as_deref(), track.title.as_deref())
        })
    };
    let mut found = find(&candidates, &languages.subtitles, true);
    if found.is_none() {
        if !addons_ready {
            return Pick::Wait;
        }
        found = [
            Some(&languages.subtitles),
            languages.second_subtitles.as_ref(),
        ]
        .into_iter()
        .flatten()
        .find_map(|language| {
            find(&candidates, language, true).or_else(|| find(&candidates, language, false))
        });
    }
    found.map_or(Pick::Off, |index| {
        Pick::Track(candidates.swap_remove(index).track)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    fn embedded(track: &'static str, language: &str) -> Candidate<&'static str> {
        Candidate {
            track,
            language: Some(language.into()),
            title: None,
            embedded: true,
            forced: false,
        }
    }

    fn addon(track: &'static str, language: &str) -> Candidate<&'static str> {
        Candidate {
            embedded: false,
            ..embedded(track, language)
        }
    }

    fn languages(second: Option<&str>) -> Languages {
        Languages {
            second_subtitles: second.map(Into::into),
            ..Preferences::default().languages()
        }
    }

    fn select(candidates: Vec<Candidate<&'static str>>, ready: bool) -> Pick<&'static str> {
        preferred_subtitle(candidates, &languages(Some("es")), ready)
    }

    #[test]
    fn embedded_tracks_win_without_waiting_for_add_ons() {
        let tracks = vec![
            addon("en-addon", "eng"),
            embedded("es", "es"),
            embedded("en", "en-US"),
        ];
        assert_eq!(select(tracks, false), Pick::Track("en"));
    }

    #[test]
    fn the_second_language_waits_for_add_ons() {
        assert_eq!(select(vec![embedded("es", "es")], false), Pick::Wait);
        let tracks = vec![embedded("es", "es"), addon("en", "eng")];
        assert_eq!(select(tracks, true), Pick::Track("en"));
        let tracks = vec![addon("es-addon", "spa"), embedded("es", "es-MX")];
        assert_eq!(select(tracks, true), Pick::Track("es"));
        assert_eq!(
            select(vec![addon("es", "Spanish")], true),
            Pick::Track("es")
        );
    }

    #[test]
    fn subtitles_stay_off_without_a_match() {
        assert_eq!(select(vec![embedded("ja", "ja")], true), Pick::Off);
        let tracks = vec![embedded("es", "es")];
        assert_eq!(
            preferred_subtitle(tracks, &languages(None), true),
            Pick::Off
        );
    }

    #[test]
    fn titles_name_the_language_when_the_tag_is_missing() {
        let track = Candidate {
            language: None,
            title: Some("English SDH".into()),
            ..embedded("en", "")
        };
        assert_eq!(select(vec![track], true), Pick::Track("en"));
    }

    #[test]
    fn forced_only_needs_a_flag_or_a_title() {
        let forced = |tracks| {
            let languages = Languages {
                forced_only: true,
                ..Preferences::default().languages()
            };
            preferred_subtitle(tracks, &languages, true)
        };
        let flagged = Candidate {
            forced: true,
            ..embedded("flagged", "en")
        };
        let signs = Candidate {
            title: Some("Signs & Songs".into()),
            ..addon("signs", "en")
        };
        let full = embedded("full", "en");
        assert_eq!(
            forced(vec![full.clone(), flagged, signs.clone()]),
            Pick::Track("flagged")
        );
        assert_eq!(forced(vec![full.clone(), signs]), Pick::Track("signs"));
        assert_eq!(forced(vec![full]), Pick::Off);
    }

    #[test]
    fn titles_keep_their_own_languages() {
        let mut titles = Titles::default();
        titles.remember("p:tt1", Choices::audio(Some("jpn"), Some("Japanese 5.1")));
        titles.remember("p:tt1", Choices::subtitles(None, Some("English (SDH)")));
        titles.remember("p:tt1", Choices::delay(-300));
        assert_eq!(
            titles.get("p:tt1"),
            Choices {
                audio: Some("ja".into()),
                subtitles: Some("en".into()),
                subtitle_delay_ms: Some(-300),
            }
        );
        assert_eq!(titles.get("other:tt1"), Choices::default());

        // An unknown language keeps the previous choice.
        titles.remember("p:tt1", Choices::subtitles_off());
        titles.remember("p:tt1", Choices::subtitles(Some("und"), Some("Signs")));
        let title = languages(Some("fr")).for_title(&titles.get("p:tt1"));
        assert_eq!(
            (title.audio.as_str(), &title.second_subtitles),
            ("ja", &None)
        );
        assert_eq!(
            preferred_subtitle(vec![embedded("en", "en")], &title, true),
            Pick::Off
        );
    }

    #[test]
    fn a_remembered_language_falls_back_to_the_usual_one() {
        let usual = Languages {
            forced_only: true,
            ..languages(Some("fr"))
        };
        let title = usual.for_title(&Choices::subtitles(Some("es"), None));
        assert_eq!(title.subtitles, "es");
        assert_eq!(title.second_subtitles.as_deref(), Some("en"));
        assert!(!title.forced_only);
    }

    #[test]
    fn only_recent_titles_are_kept() {
        let mut titles = Titles::default();
        for index in 0..=TITLE_LIMIT {
            titles.remember(&index.to_string(), Choices::subtitles_off());
        }
        assert_eq!(titles.0.len(), TITLE_LIMIT);
        assert_eq!(titles.get("0"), Choices::default());
    }
}
