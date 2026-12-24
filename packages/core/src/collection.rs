use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// A title in one page of a collection's source. Other fields pass through unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionTitle {
    pub id: String,
    #[serde(rename = "type")]
    pub media_type: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Puts the sources of a collection together. They take turns, so every one is
/// near the start, and a title that several have is there once.
pub fn merge_collection<T>(sources: Vec<Vec<T>>, key: impl Fn(&T) -> (String, String)) -> Vec<T> {
    let mut sources: Vec<_> = sources.into_iter().map(Vec::into_iter).collect();
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    while !sources.is_empty() {
        sources.retain_mut(|source| {
            let title = source.next();
            let more = title.is_some();
            merged.extend(title.filter(|title| seen.insert(key(title))));
            more
        });
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_take_turns_and_titles_are_there_once() {
        let sources = vec![vec!["a", "b", "c"], vec!["d"], vec![], vec!["b", "a", "e"]];
        let merged = merge_collection(sources, |id| ("movie".into(), id.to_string()));
        assert_eq!(merged, ["a", "d", "b", "c", "e"]);
    }
}
