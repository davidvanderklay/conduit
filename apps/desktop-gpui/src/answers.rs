//! What add-ons answered last. Pages show it while they ask again, and Home
//! has it from the start.

use crate::{api::Addon, library::Key, meta::Meta, store};
use anyhow::Result;
use conduit_core::CatalogItem;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};

const FILE: &str = "home.json";
/// Titles of one catalog in the file.
const SAVED: usize = 30;

#[derive(Default, Serialize, Deserialize)]
struct Answers {
    catalogs: HashMap<String, Vec<CatalogItem>>,
    titles: HashMap<String, Meta>,
}

static ANSWERS: LazyLock<Mutex<Answers>> =
    LazyLock::new(|| Mutex::new(store::read(FILE).unwrap_or_default()));

fn catalog_key(addon: &Addon, media_type: &str, id: &str) -> String {
    format!("{}:{media_type}:{id}", addon.id)
}

/// The start of a catalog, as it was last time.
pub fn last_catalog(addon: &Addon, media_type: &str, id: &str) -> Option<Vec<CatalogItem>> {
    let key = catalog_key(addon, media_type, id);
    ANSWERS.lock().catalogs.get(&key).cloned()
}

/// The start of a catalog.
pub async fn catalog(addon: &Addon, media_type: &str, id: &str) -> Result<Vec<CatalogItem>> {
    let items = addon.catalog(media_type, id, Vec::new()).await?;
    remember_catalog(addon, media_type, id, &items);
    Ok(items)
}

pub fn remember_catalog(addon: &Addon, media_type: &str, id: &str, items: &[CatalogItem]) {
    let key = catalog_key(addon, media_type, id);
    ANSWERS.lock().catalogs.insert(key, items.to_vec());
}

/// What Continue Watching needed to know about a title last time.
pub fn last_title((media_type, id): &Key) -> Option<Meta> {
    let key = format!("{media_type}:{id}");
    ANSWERS.lock().titles.get(&key).cloned()
}

pub fn remember_title((media_type, id): &Key, meta: Meta) {
    let key = format!("{media_type}:{id}");
    ANSWERS.lock().titles.insert(key, meta);
}

/// Writes what Home shows: these catalogs and titles. Call this off the UI
/// thread.
pub fn save(catalogs: &[(&Addon, &str, &str)], titles: &[Key]) {
    let shown = {
        let answers = ANSWERS.lock();
        let catalogs = catalogs.iter().filter_map(|(addon, media_type, id)| {
            let key = catalog_key(addon, media_type, id);
            let items = answers.catalogs.get(&key)?;
            Some((key, items.iter().take(SAVED).cloned().collect()))
        });
        let titles = titles.iter().filter_map(|(media_type, id)| {
            let key = format!("{media_type}:{id}");
            Some((key.clone(), answers.titles.get(&key)?.clone()))
        });
        Answers {
            catalogs: catalogs.collect(),
            titles: titles.collect(),
        }
    };
    if let Err(error) = store::write(FILE, &shown) {
        eprintln!("could not save what Home shows: {error:#}");
    }
}

pub fn forget() {
    *ANSWERS.lock() = Answers::default();
    store::remove(FILE);
}
