//! Collections: rows a profile puts together from catalogs and single titles.
//!
//! Pages see them as the catalogs of one more add-on, as in
//! `apps/web/src/lib/collections.ts`.

use crate::{
    answers,
    api::{Addon, Api, Profile},
    library,
    meta::catalog_title,
};
use anyhow::Result;
use conduit_core::{AddonManifest, CatalogDescriptor, CatalogItem, collection::merge_collection};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::Arc};

const ADDON: &str = "conduit.collections";
pub const MEDIA_TYPE: &str = "collection";
/// The longest name the server takes.
pub const NAME_LENGTH: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Source {
    Known(KnownSource),
    /// From a newer version. It shows nothing here, but saving keeps it.
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KnownSource {
    Catalog {
        /// The id in the add-on's manifest.
        addon: String,
        #[serde(rename = "type")]
        media_type: String,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        genre: Option<String>,
    },
    Title {
        #[serde(rename = "type")]
        media_type: String,
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poster: Option<String>,
    },
    /// A list on TMDB, which the server loads.
    Tmdb {
        #[serde(rename = "type")]
        list: String,
        id: String,
        name: String,
    },
}

/// The kinds of lists on TMDB, and what to call them.
pub const TMDB_LISTS: [(&str, &str); 3] = [
    ("franchise", "Franchise"),
    ("person", "Person"),
    ("network", "Network"),
];

/// The titles each source of a collection has sent so far, or `None` for one
/// that has ended. Empty at the start.
pub type Cursor = Vec<Option<Vec<library::Key>>>;

impl Source {
    pub fn title(item: &CatalogItem) -> Self {
        Self::Known(KnownSource::Title {
            media_type: item.media_type.clone(),
            id: item.id.clone(),
            name: item.name.clone(),
            poster: item.poster.clone(),
        })
    }

    fn is_title(&self) -> bool {
        matches!(self, Self::Known(KnownSource::Title { .. }))
    }

    /// Whether this is the title itself, not a catalog that has it.
    pub fn is(&self, item: &CatalogItem) -> bool {
        matches!(self, Self::Known(KnownSource::Title { media_type, id, .. })
            if *media_type == item.media_type && *id == item.id)
    }

    /// What to call it, and where it is from.
    pub fn label(&self, addons: &[Addon]) -> (String, String) {
        let Self::Known(source) = self else {
            return (
                "Unknown source".into(),
                "Update conduit to see what this is".into(),
            );
        };
        let (addon, media_type, id, genre) = match source {
            KnownSource::Title { name, .. } => return (name.clone(), "Title".into()),
            KnownSource::Tmdb { list, name, .. } => {
                let mut kinds = TMDB_LISTS.iter();
                let kind = kinds.find(|(kind, _)| kind == list);
                return (
                    name.clone(),
                    kind.map_or(list.as_str(), |kind| kind.1).into(),
                );
            }
            KnownSource::Catalog {
                addon,
                media_type,
                id,
                genre,
            } => (addon, media_type, id, genre),
        };
        let from = addons.iter().find(|other| other.manifest_id == *addon);
        let mut catalogs = from.iter().flat_map(|addon| &addon.manifest.catalogs);
        let catalog = catalogs.find(|other| other.id == *id && other.media_type == *media_type);
        let name = catalog.and_then(|catalog| catalog.name.as_ref());
        let mut title = catalog_title(name.unwrap_or(id), media_type);
        if let Some(genre) = genre {
            title = format!("{title} · {genre}");
        }
        let from = from.map(|addon| addon.manifest.name.clone());
        (
            title,
            from.unwrap_or_else(|| format!("{addon} is not installed")),
        )
    }

    /// The titles after the first `skip`.
    async fn page(&self, api: &Api, addons: &[Addon], skip: usize) -> Result<Vec<CatalogItem>> {
        match self {
            Self::Unknown(_) => Ok(Vec::new()),
            Self::Known(KnownSource::Tmdb { list, id, .. }) => {
                api.tmdb_titles(list, id, skip).await
            }
            Self::Known(KnownSource::Title {
                media_type,
                id,
                name,
                poster,
            }) => Ok(vec![CatalogItem {
                id: id.clone(),
                media_type: media_type.clone(),
                name: name.clone(),
                poster: poster.clone(),
                ..Default::default()
            }]),
            Self::Known(KnownSource::Catalog {
                addon,
                media_type,
                id,
                genre,
            }) => {
                let Some(addon) = addons.iter().find(|other| other.manifest_id == *addon) else {
                    return Ok(Vec::new());
                };
                let genre = genre.clone().map(|genre| ("genre", genre));
                let skip = (skip > 0).then(|| ("skip", skip.to_string()));
                let extras = genre.into_iter().chain(skip).collect();
                addon.catalog(media_type, id, extras).await
            }
        }
    }
}

impl Collection {
    /// Says how much is in it.
    pub fn summary(&self) -> String {
        let titles = self.sources.iter().filter(|source| source.is_title());
        let titles = titles.count();
        let lists = self.sources.iter();
        let lists =
            lists.filter(|source| matches!(source, Source::Known(KnownSource::Tmdb { .. })));
        let lists = lists.count();
        let count = |count: usize, name: &str| match count {
            0 => None,
            1 => Some(format!("1 {name}")),
            _ => Some(format!("{count} {name}s")),
        };
        // Sources only a newer version knows count as catalogs.
        let catalogs = count(self.sources.len() - titles - lists, "catalog");
        let parts = [catalogs, count(lists, "TMDB list"), count(titles, "title")];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        if parts.is_empty() {
            "Empty".into()
        } else {
            parts.join(" · ")
        }
    }
}

/// The catalogs of a profile's add-ons, and its collections as those of one
/// more add-on at the end.
#[derive(Clone)]
pub struct Catalogs {
    api: Api,
    pub addons: Arc<[Addon]>,
    collections: Arc<[Collection]>,
}

impl Catalogs {
    pub fn new(api: &Api, addons: &[Addon], profile: &Profile) -> Self {
        let collections: Arc<[_]> = profile.collections.iter().flatten().cloned().collect();
        let own = (!collections.is_empty()).then(|| addon(&profile.id, &collections));
        Self {
            api: api.clone(),
            addons: addons.iter().cloned().chain(own).collect(),
            collections,
        }
    }

    /// The collection that a catalog stands for.
    pub fn collection(&self, addon: usize, id: &str) -> Option<&Collection> {
        let mut collections = self.collections.iter();
        let own = self.addons.get(addon)?.manifest_id == ADDON;
        collections.find(|collection| own && collection.id == id)
    }

    /// The part of a collection at `cursor`, and where it goes on. A source
    /// that fails is left out unless nothing else is there.
    pub async fn page(
        &self,
        collection: &Collection,
        cursor: &Cursor,
    ) -> Result<(Vec<CatalogItem>, Cursor)> {
        let sources = &collection.sources;
        let start = vec![Some(Vec::new()); sources.len()];
        let cursor = if cursor.is_empty() { &start } else { cursor };
        let pages = sources.iter().zip(cursor).map(async |(source, sent)| {
            let Some(sent) = sent else {
                return Ok(Vec::new());
            };
            source.page(&self.api, &self.addons, sent.len()).await
        });
        let mut failed = None;
        let pages: Vec<_> = join_all(pages)
            .await
            .into_iter()
            .map(|page| {
                page.map_err(|error| failed = Some(error))
                    .unwrap_or_default()
            })
            .collect();
        if let Some(error) = failed.filter(|_| pages.iter().all(Vec::is_empty)) {
            return Err(error);
        }
        let next = pages.iter().zip(sources).zip(cursor);
        let next = next.map(|((page, source), sent)| {
            let sent = sent.as_ref().filter(|_| !source.is_title())?;
            // An add-on without pages sends the same titles again.
            let known: HashSet<_> = sent.iter().collect();
            let keys: Vec<_> = page.iter().map(library::key).collect();
            let more = keys.iter().any(|key| !known.contains(key));
            more.then(|| [sent.as_slice(), &keys].concat())
        });
        let next = next.collect();
        Ok((merge_collection(pages, library::key), next))
    }

    /// Keeps the first page of a collection for the next time it opens. Call
    /// this only while the collection still has the sources that were loaded.
    pub fn remember(&self, id: &str, items: &[CatalogItem]) {
        if let Some(addon) = self.addons.last() {
            answers::remember_catalog(addon, MEDIA_TYPE, id, items);
        }
    }
}

fn addon(profile: &str, collections: &[Collection]) -> Addon {
    let catalogs = collections.iter().map(|collection| CatalogDescriptor {
        id: collection.id.clone(),
        media_type: MEDIA_TYPE.into(),
        name: Some(collection.name.clone()),
        extra: Vec::new(),
    });
    Addon {
        // An import can give two profiles a collection with the same id.
        id: format!("{ADDON}:{profile}"),
        manifest_id: ADDON.into(),
        manifest_url: String::new(),
        manifest: AddonManifest {
            id: ADDON.into(),
            version: "1".into(),
            name: "Collection".into(),
            description: None,
            logo: None,
            background: None,
            resources: Vec::new(),
            types: vec![MEDIA_TYPE.into()],
            catalogs: catalogs.collect(),
            id_prefixes: Vec::new(),
        },
        enabled: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Session;
    use serde_json::json;

    #[test]
    fn saving_keeps_sources_from_newer_versions() {
        let saved = json!({
            "id": "a",
            "name": "Mine",
            "sources": [
                { "kind": "catalog", "addon": "org.test", "type": "movie", "id": "top" },
                { "kind": "franchise", "id": 10 },
                { "kind": "title", "type": "movie", "id": "tt1", "name": "One" },
                { "kind": "tmdb", "type": "person", "id": "31", "name": "Tom Hanks" },
            ],
        });
        let collection: Collection = serde_json::from_value(saved.clone()).unwrap();
        assert!(matches!(collection.sources[1], Source::Unknown(_)));
        assert_eq!(collection.summary(), "2 catalogs · 1 TMDB list · 1 title");
        let label = collection.sources[3].label(&[]);
        assert_eq!(label, ("Tom Hanks".into(), "Person".into()));
        assert_eq!(serde_json::to_value(&collection).unwrap(), saved);
    }

    #[test]
    fn profiles_do_not_share_what_a_collection_showed() {
        let catalogs = |profile: &str| {
            let profile = Profile {
                id: profile.into(),
                collections: Some(vec![Collection {
                    id: "imported".into(),
                    name: "Mine".into(),
                    sources: Vec::new(),
                }]),
                ..Default::default()
            };
            let api = Api::new(Session::new(String::new(), String::new()));
            Catalogs::new(&api, &[], &profile)
        };
        let (one, other) = (catalogs("one"), catalogs("other"));
        assert!(one.collection(0, "imported").is_some());
        // `answers` keeps what a catalog showed by this id, and Home keeps its rows by the other.
        assert_ne!(one.addons[0].id, other.addons[0].id);
        assert_eq!(one.addons[0].manifest_id, other.addons[0].manifest_id);
    }

    #[test]
    fn titles_are_on_the_first_page_only() {
        let item = |id: &str| CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: id.into(),
            ..Default::default()
        };
        let sources = [item("a"), item("b"), item("a")];
        let profile = Profile {
            collections: Some(vec![Collection {
                id: "mine".into(),
                name: "Mine".into(),
                sources: sources.iter().map(Source::title).collect(),
            }]),
            ..Default::default()
        };
        let api = Api::new(Session::new(String::new(), String::new()));
        let catalogs = Catalogs::new(&api, &[], &profile);
        let collection = catalogs.collection(0, "mine").unwrap();
        let page = futures::executor::block_on(catalogs.page(collection, &Cursor::new()));
        let (items, next) = page.unwrap();
        assert_eq!(items, [item("a"), item("b")]);
        assert_eq!(next, [None, None, None]);
    }
}
