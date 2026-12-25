//! Conduit's native desktop client.
//!
//! `conduit` signs in to a server. `conduit <file or URL>` only plays
//! that file.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod add_to_collection;
mod addon_source;
mod addons_page;
mod answers;
mod api;
#[cfg(target_os = "macos")]
mod app_menu;
mod app_update;
mod browser_sign_in;
mod calendar;
mod chrome;
mod cinemeta;
mod collections;
mod continuing;
mod details;
mod discover;
mod episodes;
mod external_player;
mod focus;
mod hero;
mod home;
mod household;
mod images;
mod input;
mod languages;
mod library;
mod library_page;
mod media_session;
mod memory;
mod menu;
mod meta;
mod motion;
mod opening;
mod page;
mod party;
mod party_dialog;
mod pin;
mod player;
mod posters;
mod preferences;
mod profiles;
mod prompt;
mod queue;
mod queue_panel;
mod ratings;
mod scrollbar;
mod search;
mod select;
mod server;
mod settings;
mod sign_in;
mod skip;
mod slider;
mod socket;
mod sources;
mod store;
mod subtitle_sync;
mod theme;
mod torrent;
mod up_next;
mod updates;
mod video;
mod wheel;
mod zoom;

use crate::focus::Press as _;
use crate::zoom::px;
use add_to_collection::{AddEvent, AddToCollection};
use addons_page::{AddonsEvent, AddonsPage};
use anyhow::Result;
use api::{Accounts, Addon, Api, Checkpoint, Profile, ProfileValues, Session, Watching};
use app_update::AppUpdate;
use calendar::Calendar;
use collections::Collection;
use conduit_core::{CatalogItem, media::is_playback_complete, playback::is_playable_stream_url};
use continuing::ContinuePage;
use details::{Details, DetailsEvent, Playback};
use discover::{BrowseTarget, Discover};
use futures::future::join_all;
use gpui::{
    App, AppContext as _, Bounds, Context, Div, Entity, FocusHandle, Focusable as _, IntoElement,
    MouseButton, PromptLevel, Render, SharedString, Task, TaskExt as _, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowOptions, deferred, div, prelude::*, size,
};
use home::Home;
use household::{HouseholdEvent, HouseholdSetup};
use library::Library;
use library_page::{LibraryEvent, LibraryPage};
use party::{Media, Party, PartyEvent};
use party_dialog::PartyDialog;
use pin::{LockEvent, LockScreen};
use player::{Extras, PlayerEvent, PlayerView, Progress};
use posters::{Collect, OpenTitle, Posters, Start};
use profiles::{CreateEvent, CreateProfile, MenuEvent, ProfileMenu};
use queue::{Queue, QueueItem};
use queue_panel::{QueueEvent, QueuePanel};
use search::Search;
use settings::{Page as SettingsSection, SettingsEvent, SettingsPage};
use sign_in::SignIn;
use sources::SourceList;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use theme::{alpha, icon};
use updates::Updates;

/// The packages use it too, and so did the Electron version.
const APP_ID: &str = "media.conduit.desktop";

/// The interval the web player saves at.
const SAVE_EVERY: Duration = Duration::from_secs(15);

struct Conduit {
    app_update: Entity<AppUpdate>,
    page: Page,
    section: Section,
    /// Where Settings opens.
    settings_section: SettingsSection,
    /// Covers the page while open.
    details: Option<Entity<Details>>,
    /// Covers everything while open.
    player: Option<Entity<PlayerView>>,
    checkpoints: Option<Checkpoints>,
    /// The drawer over Home.
    queue_panel: Option<Entity<QueuePanel>>,
    profile_menu: Option<Entity<ProfileMenu>>,
    /// The dialog that adds a profile.
    create_profile: Option<Entity<CreateProfile>>,
    /// The dialog that puts a title into collections.
    add_to_collection: Option<Entity<AddToCollection>>,
    /// The dialog for watching together, and what had the keyboard before it.
    party_dialog: Option<(Entity<PartyDialog>, Option<FocusHandle>)>,
    /// Opens a profile. Replacing it cancels the previous one.
    connecting: Task<()>,
    /// Opens a title once its age rating is known. Replacing it cancels the previous one.
    opening: Task<()>,
    /// The profile that was just added here, which opens without its PIN.
    added: Option<String>,
    /// Home and Discover show add-ons or rows that have changed since.
    outdated: bool,
    /// The sidebar entry under the mouse, which shows its label.
    hovered: Option<&'static str>,
}

#[expect(clippy::large_enum_variant, reason = "there is only one page")]
enum Page {
    Loading,
    SignIn(Entity<SignIn>),
    /// The account has no profile yet.
    Household(Entity<HouseholdSetup>, Api),
    /// The profile takes a PIN to open.
    Locked(Entity<LockScreen>, Api),
    Home(Entity<Home>, Account),
}

/// What the sidebar switches between.
#[derive(Clone)]
enum Section {
    Home,
    /// All of Continue Watching, which Home leads to.
    Continue(Entity<ContinuePage>),
    Discover,
    Library(Entity<LibraryPage>),
    Calendar(Entity<Calendar>),
    Addons(Entity<AddonsPage>),
    Updates,
    Settings(Entity<SettingsPage>),
}

/// The sidebar's entries: icon and label.
const SECTIONS: [(&str, &str); 7] = [
    ("house", "Home"),
    ("compass", "Discover"),
    ("library", "Library"),
    ("calendar-days", "Calendar"),
    ("puzzle", "Add-ons"),
    ("download", "Updates"),
    ("settings", "Settings"),
];
/// Places in `SECTIONS` that other pages open.
const DISCOVER: usize = 1;
const ADDONS: usize = 4;
const UPDATES: usize = 5;
const SETTINGS: usize = 6;

impl Section {
    /// Its place in `SECTIONS`.
    fn index(&self) -> usize {
        match self {
            Self::Home | Self::Continue(_) => 0,
            Self::Discover => DISCOVER,
            Self::Library(_) => 2,
            Self::Calendar(_) => 3,
            Self::Addons(_) => ADDONS,
            Self::Updates => UPDATES,
            Self::Settings(_) => SETTINGS,
        }
    }
}

#[derive(Clone)]
struct Account {
    posters: Entity<Posters>,
    /// Keeps its catalog while other pages are open.
    discover: Entity<Discover>,
    api: Api,
    accounts: Arc<Accounts>,
    profile: Arc<Profile>,
    /// Also those that are turned off.
    addons: Arc<[Addon]>,
    queue: Entity<Queue>,
    library: Entity<Library>,
    search: Entity<Search>,
    updates: Entity<Updates>,
    party: Entity<Party>,
}

/// Saves one playback's position to the server.
struct Checkpoints {
    watching: Watching,
    session: Arc<str>,
    sequence: u32,
    saved_at: Instant,
    latest: Option<Progress>,
}

impl Conduit {
    fn new(start: Opening, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.on_focus_lost(window, |_, window, cx| focus::lost(window, cx))
            .detach();
        let mut app = Self {
            app_update: cx.new(AppUpdate::new),
            page: Page::Loading,
            section: Section::Home,
            settings_section: SettingsSection::Profile,
            details: None,
            player: None,
            checkpoints: None,
            queue_panel: None,
            profile_menu: None,
            create_profile: None,
            add_to_collection: None,
            party_dialog: None,
            connecting: Task::ready(()),
            opening: Task::ready(()),
            added: None,
            outdated: false,
            hovered: None,
        };
        menu::observe(cx);
        addon_source::observe(cx);
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active()
                && let Page::Home(_, account) = &this.page
            {
                account.queue.update(cx, |queue, cx| queue.reload(cx));
                account
                    .library
                    .update(cx, |library, cx| library.refresh(cx).detach());
                this.reload_profile(window, cx);
            }
        })
        .detach();
        match start {
            Opening::File(url) => {
                let name = Path::new(&url).file_name().and_then(|name| name.to_str());
                let title = name.unwrap_or(&url).to_owned();
                app.play(
                    video::Source {
                        url,
                        title,
                        start: 0.,
                        ..Default::default()
                    },
                    None,
                    window,
                    cx,
                );
            }
            Opening::Account(api, account) => app.open(api, account, window, cx),
            Opening::SignIn => app.show_sign_in(None, window, cx),
        }
        app
    }

    fn show_sign_in(
        &mut self,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = cx.new(|cx| SignIn::new(error, window, cx));
        cx.subscribe_in(&form, window, |this, _, session: &Session, window, cx| {
            if let Err(error) = session.save() {
                eprintln!("could not save the session: {error:#}");
            }
            this.connect(Api::new(session.clone()), None, window, cx);
        })
        .detach();
        window.focus(&form.focus_handle(cx), cx);
        self.page = Page::SignIn(form);
        cx.notify();
    }

    /// Opens the wanted profile, or the one that was open last. The current
    /// page stays until everything is there.
    fn connect(
        &mut self,
        api: Api,
        wanted: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.page, Page::Home(..)) {
            self.page = Page::Loading;
            cx.notify();
        }
        let account = cx.background_spawn(load_account(api.clone(), wanted));
        self.open(api, account, window, cx);
    }

    fn open(
        &mut self,
        api: Api,
        account: Task<Result<Option<Loaded>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connecting = cx.spawn_in(window, async move |this, cx| {
            let result = account.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(Some((accounts, profile, addons))) => {
                    profiles::remember(&profile.id);
                    let added = this.added.take().is_some_and(|id| id == profile.id);
                    if profile.lock.is_some() && !added {
                        this.show_lock(api, (accounts, profile, addons), window, cx);
                    } else {
                        this.show_home(api, accounts, profile, addons, window, cx);
                    }
                }
                Ok(None) => this.show_household(api, window, cx),
                Err(error) => this.connect_failed(format!("{error:#}").into(), window, cx),
            });
        });
    }

    /// Asks for the profile's PIN. Nothing of the profile that was open before stays behind it.
    fn show_lock(&mut self, api: Api, open: Loaded, window: &mut Window, cx: &mut Context<Self>) {
        let (accounts, profile, _) = open.clone();
        let page = cx.new(|cx| LockScreen::new(api.clone(), accounts, profile, cx));
        cx.subscribe_in(&page, window, move |this, _, event, window, cx| {
            let Page::Locked(_, api) = &this.page else {
                return;
            };
            let api = api.clone();
            match event {
                LockEvent::Opened => {
                    let (accounts, profile, addons) = open.clone();
                    this.show_home(api, accounts, profile, addons, window, cx);
                }
                LockEvent::Select(id) => this.connect(api, Some(id.clone()), window, cx),
                LockEvent::SignOut => this.sign_out(window, cx),
            }
        })
        .detach();
        self.opening = Task::ready(());
        self.details = None;
        self.queue_panel = None;
        self.profile_menu = None;
        self.create_profile = None;
        self.add_to_collection = None;
        self.party_dialog = None;
        self.section = Section::Home;
        window.focus(&page.focus_handle(cx), cx);
        self.page = Page::Locked(page, api);
        cx.notify();
    }

    fn show_household(&mut self, api: Api, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.new(|cx| HouseholdSetup::new(api.clone(), window, cx));
        cx.subscribe_in(&page, window, |this, _, event, window, cx| match event {
            HouseholdEvent::Created => {
                if let Page::Household(_, api) = &this.page {
                    this.connect(api.clone(), None, window, cx);
                }
            }
            HouseholdEvent::SignOut => this.sign_out(window, cx),
        })
        .detach();
        window.focus(&page.focus_handle(cx), cx);
        self.page = Page::Household(page, api);
        cx.notify();
    }

    fn connect_failed(&mut self, error: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.profile_menu {
            menu.update(cx, |menu, cx| menu.failed(error, cx));
        } else if let Page::Home(_, account) = &self.page {
            // The new profile exists, so the dialog must not offer to add it again.
            self.create_profile = None;
            let notice = format!("Could not open the new profile: {error}");
            account
                .queue
                .update(cx, |queue, cx| queue.show_notice(notice, cx));
        } else {
            self.show_sign_in(Some(error), window, cx);
        }
    }

    fn open_profile_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (accounts, profile) = (account.accounts.clone(), account.profile.clone());
        let menu = cx.new(|cx| ProfileMenu::new(accounts, profile, cx));
        cx.subscribe_in(&menu, window, |this, _, event, window, cx| match event {
            MenuEvent::Select(id) => {
                if let Page::Home(_, account) = &this.page {
                    this.connect(account.api.clone(), Some(id.clone()), window, cx);
                }
            }
            MenuEvent::Create => {
                this.close_profile_menu(cx);
                this.open_create_profile(window, cx);
            }
            MenuEvent::AddOns => {
                this.close_profile_menu(cx);
                this.navigate(ADDONS, window, cx);
            }
            MenuEvent::Settings => {
                this.close_profile_menu(cx);
                this.navigate(SETTINGS, window, cx);
            }
            MenuEvent::Updates => {
                this.close_profile_menu(cx);
                this.navigate(UPDATES, window, cx);
            }
            MenuEvent::SignOut => this.sign_out(window, cx),
            MenuEvent::Close => this.close_profile_menu(cx),
        })
        .detach();
        window.focus(&menu.focus_handle(cx), cx);
        self.profile_menu = Some(menu);
        cx.notify();
    }

    fn close_profile_menu(&mut self, cx: &mut Context<Self>) {
        self.profile_menu = None;
        self.connecting = Task::ready(());
        cx.notify();
    }

    fn open_create_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, open) = (account.api.clone(), account.profile.clone());
        let profiles = account.accounts.household(&open.household);
        let dialog = cx.new(|cx| CreateProfile::new(api, profiles, &open, cx));
        cx.subscribe_in(&dialog, window, |this, _, event, window, cx| match event {
            CreateEvent::Create(values) => this.create_profile(values.clone(), window, cx),
            CreateEvent::Close => {
                this.create_profile = None;
                cx.notify();
            }
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.create_profile = Some(dialog);
        cx.notify();
    }

    fn open_add_to_collection(
        &mut self,
        item: CatalogItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, profile) = (account.api.clone(), account.profile.id.clone());
        let collections = account.profile.collections.clone().unwrap_or_default();
        let dialog = cx.new(|cx| AddToCollection::new(api, profile, collections, item, cx));
        cx.subscribe(&dialog, |this, _, event, cx| match event {
            AddEvent::Changed(collections) => this.set_collections(collections.clone(), cx),
            AddEvent::Close => {
                this.add_to_collection = None;
                cx.notify();
            }
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.add_to_collection = Some(dialog);
        cx.notify();
    }

    fn set_collections(&mut self, collections: Vec<Collection>, cx: &mut Context<Self>) {
        let Page::Home(home, account) = &mut self.page else {
            return;
        };
        Arc::make_mut(&mut account.profile).collections = Some(collections);
        let (profile, library) = (&account.profile, &account.library);
        home.update(cx, |home, cx| home.set_collections(profile, cx));
        account.discover.update(cx, |discover, cx| {
            discover.set_collections(profile, library, cx);
        });
    }

    /// Another device may have changed its collections or age limit.
    fn reload_profile(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, before) = (account.api.clone(), account.profile.clone());
        let accounts_before = account.accounts.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(accounts) = api.accounts().await else {
                return;
            };
            let mut profiles = accounts.profiles.iter().cloned();
            let Some(profile) = profiles.find(|profile| profile.id == before.id) else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // A change made here in the meantime is newer.
                let Page::Home(_, account) = &this.page else {
                    return;
                };
                let same = account.profile.id == before.id
                    && account.profile.collections == before.collections;
                if let Some(collections) = profile.collections.clone()
                    && same
                    && before.collections.as_ref() != Some(&collections)
                {
                    this.set_collections(collections, cx);
                }
                let Page::Home(_, account) = &this.page else {
                    return;
                };
                if Arc::ptr_eq(&account.accounts, &accounts_before)
                    && account.profile.collections == profile.collections
                    && before.rating_limit != profile.rating_limit
                {
                    this.set_accounts(Arc::new(accounts), cx);
                    this.recheck_details(window, cx);
                }
            });
        })
        .detach();
    }

    /// Adds a profile and opens it.
    fn create_profile(
        &mut self,
        values: ProfileValues,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, household) = (account.api.clone(), account.profile.household.clone());
        self.connecting = cx.spawn_in(window, async move |this, cx| {
            let created = api.create_profile(&household, &values).await;
            let _ = this.update_in(cx, |this, window, cx| match created {
                Ok(id) => {
                    this.added = Some(id.clone());
                    this.connect(api, Some(id), window, cx);
                }
                Err(error) => {
                    if let Some(dialog) = &this.create_profile {
                        let error = format!("{error:#}").into();
                        dialog.update(cx, |dialog, cx| dialog.failed(error, cx));
                    }
                }
            });
        });
    }

    fn show_home(
        &mut self,
        api: Api,
        accounts: Arc<Accounts>,
        profile: Arc<Profile>,
        addons: Arc<[Addon]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let installed = addons;
        let addons = enabled(&installed);
        let queue = cx.new(|cx| Queue::new(api.clone(), profile.clone(), cx));
        cx.observe(&queue, |this, _, cx| {
            this.update_up_next(cx);
            cx.notify();
        })
        .detach();
        let library = cx.new(|cx| {
            Library::new(
                api.clone(),
                profile.clone(),
                addons.clone(),
                queue.clone(),
                cx,
            )
        });
        let posters = cx.new(|cx| Posters::new(queue.clone(), library.clone(), cx));
        cx.subscribe_in(&posters, window, |this, _, open: &OpenTitle, window, cx| {
            this.show_details(open.clone(), window, cx);
        })
        .detach();
        cx.subscribe_in(&posters, window, |this, _, Collect(item), window, cx| {
            this.open_add_to_collection(item.clone(), window, cx);
        })
        .detach();
        let search = cx.new(|cx| Search::new(addons, posters.clone(), cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let home = cx.new(|cx| Home::new(&profile, library.clone(), posters.clone(), cx));
        cx.subscribe(&home, |this, _, target, cx| this.browse(target, cx))
            .detach();
        let discover = cx.new(|cx| Discover::new(&profile, &library, posters.clone(), cx));
        let party = cx.new(|cx| Party::new(api.clone(), profile.id.clone(), cx));
        cx.observe(&party, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&party, window, |this, _, event, window, cx| {
            if let PartyEvent::Media(media) = event {
                this.open_shared(media, window, cx);
            }
        })
        .detach();
        let app = self.app_update.clone();
        let updates =
            cx.new(|cx| Updates::new(app, api.clone(), &accounts.email, party.clone(), cx));
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        let account = Account {
            posters,
            discover,
            api,
            accounts,
            profile,
            addons: installed,
            queue,
            library,
            search,
            updates,
            party,
        };
        self.page = Page::Home(home, account);
        self.opening = Task::ready(());
        self.outdated = false;
        self.profile_menu = None;
        self.create_profile = None;
        self.add_to_collection = None;
        self.party_dialog = None;
        // Its page belongs to the previous profile.
        self.navigate(self.section.index(), window, cx);
    }

    fn set_addons(&mut self, installed: Arc<[Addon]>, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &mut self.page else {
            return;
        };
        let (old, new) = (enabled(&account.addons), enabled(&installed));
        account.addons = installed;
        if old == new {
            return;
        }
        let account = account.clone();
        account
            .library
            .update(cx, |library, cx| library.set_addons(new.clone(), cx));
        account
            .search
            .update(cx, |search, cx| search.set_addons(new, cx));
        if let Section::Settings(page) = &self.section {
            let addons = account.addons.clone();
            page.update(cx, |page, cx| page.set_addons(addons, cx));
        }
        self.outdated = true;
        // One can leave before the change is through.
        if !matches!(self.section, Section::Addons(_)) {
            self.rebuild(cx);
        }
    }

    /// Takes over what the settings changed about the profiles.
    fn set_accounts(&mut self, accounts: Arc<Accounts>, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &mut self.page else {
            return;
        };
        let mut profiles = accounts.profiles.iter();
        let Some(profile) = profiles.find(|profile| profile.id == account.profile.id) else {
            return;
        };
        // An import brings collections.
        self.outdated |= account.profile.collections != profile.collections;
        account.profile = Arc::new(profile.clone());
        account.accounts = accounts;
        let (library, profile) = (account.library.clone(), account.profile.clone());
        library.update(cx, |library, cx| library.set_profile(profile, cx));
        cx.notify();
    }

    fn reload_addons(&self, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, id) = (account.api.clone(), account.profile.id.clone());
        cx.spawn(async move |this, cx| match api.addons(&id).await {
            Ok(addons) => {
                let _ = this.update(cx, |this, cx| {
                    if this.is_open(&id) {
                        this.set_addons(addons.into(), cx);
                    }
                });
            }
            Err(error) => eprintln!("could not load the profile's add-ons: {error:#}"),
        })
        .detach();
    }

    /// Whether this is the profile being used.
    fn is_open(&self, profile: &str) -> bool {
        matches!(&self.page, Page::Home(_, account) if account.profile.id == profile)
    }

    fn settings_changed(
        &mut self,
        event: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SettingsEvent::Profiles(accounts) => {
                self.set_accounts(accounts.clone(), cx);
                // They may be linked, or copied from another profile.
                self.reload_addons(cx);
            }
            SettingsEvent::HomeRows(rows) => {
                if let Page::Home(_, account) = &mut self.page {
                    Arc::make_mut(&mut account.profile).home_rows = rows.clone();
                    self.outdated = true;
                }
            }
            SettingsEvent::Collections(collections) => {
                self.set_collections(collections.clone(), cx);
            }
            SettingsEvent::Open(id) => {
                self.added = Some(id.clone());
                if let Page::Home(_, account) = &self.page {
                    self.connect(account.api.clone(), Some(id.clone()), window, cx);
                }
            }
            SettingsEvent::AddOns => self.navigate(ADDONS, window, cx),
            SettingsEvent::Updates => self.navigate(UPDATES, window, cx),
            SettingsEvent::Turned(section) => self.settings_section = *section,
            SettingsEvent::Synced | SettingsEvent::Imported => {
                if let Page::Home(_, account) = &self.page {
                    account
                        .library
                        .update(cx, |library, cx| library.refresh(cx).detach());
                }
                if let SettingsEvent::Imported = event {
                    self.reload_addons(cx);
                }
            }
            SettingsEvent::SignOut => self.sign_out(window, cx),
        }
    }

    /// Loads Home and Discover again if add-ons or Home's rows have changed.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.outdated) {
            return;
        }
        let Page::Home(home, account) = &mut self.page else {
            return;
        };
        let (library, posters) = (&account.library, &account.posters);
        *home = cx.new(|cx| Home::new(&account.profile, library.clone(), posters.clone(), cx));
        cx.subscribe(home, |this, _, target, cx| this.browse(target, cx))
            .detach();
        let profile = &account.profile;
        account.discover = cx.new(|cx| Discover::new(profile, library, posters.clone(), cx));
        cx.notify();
    }

    /// Opens one of `SECTIONS`, also from search results.
    fn navigate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild(cx);
        let Page::Home(home, account) = &self.page else {
            return;
        };
        let (home, account) = (home.clone(), account.clone());
        account.search.update(cx, |search, cx| search.close(cx));
        self.section = match index {
            DISCOVER => Section::Discover,
            2 => {
                let Account {
                    library, posters, ..
                } = account;
                let page = cx.new(|cx| LibraryPage::new(library, posters, cx));
                cx.subscribe_in(&page, window, |this, _, event, window, cx| match event {
                    LibraryEvent::Browse => this.navigate(DISCOVER, window, cx),
                    LibraryEvent::Import => {
                        this.settings_section = SettingsSection::Data;
                        this.navigate(SETTINGS, window, cx);
                    }
                })
                .detach();
                Section::Library(page)
            }
            3 => {
                let Account {
                    library, posters, ..
                } = account;
                Section::Calendar(cx.new(|cx| Calendar::new(library, posters, cx)))
            }
            ADDONS => {
                let Account {
                    api,
                    accounts,
                    profile,
                    addons,
                    ..
                } = account;
                let id = profile.id.clone();
                let page = cx.new(|cx| AddonsPage::new(api, profile, &accounts, addons, cx));
                cx.subscribe(&page, move |this, _, event, cx| {
                    // A late answer may be for the previous profile.
                    if !this.is_open(&id) {
                        return;
                    }
                    match event {
                        AddonsEvent::Installed(addons) => this.set_addons(addons.clone(), cx),
                        AddonsEvent::Profiles(accounts) => this.set_accounts(accounts.clone(), cx),
                    }
                })
                .detach();
                Section::Addons(page)
            }
            UPDATES => Section::Updates,
            SETTINGS => {
                let Account {
                    api,
                    accounts,
                    profile,
                    addons,
                    ..
                } = account;
                let id = profile.id.clone();
                let first = self.settings_section;
                let page = cx
                    .new(|cx| SettingsPage::new(api, accounts, profile, addons, first, window, cx));
                cx.subscribe_in(&page, window, move |this, _, event, window, cx| {
                    // A late answer may be for the previous profile.
                    if this.is_open(&id) {
                        this.settings_changed(event, window, cx);
                    }
                })
                .detach();
                Section::Settings(page)
            }
            _ => {
                home.update(cx, |home, cx| home.opened(cx));
                Section::Home
            }
        };
        cx.notify();
    }

    /// Follows a link on Home or on a title's page.
    fn browse(&mut self, target: &BrowseTarget, cx: &mut Context<Self>) {
        self.rebuild(cx);
        let Page::Home(_, account) = &self.page else {
            return;
        };
        self.details = None;
        let query = match target {
            BrowseTarget::Search(query) => query.as_str(),
            _ => "",
        };
        let field = account.search.read(cx).field.clone();
        field.update(cx, |field, cx| field.set_text(query, cx));
        match target {
            BrowseTarget::Search(_) => {}
            BrowseTarget::ContinueWatching => {
                let (library, posters) = (account.library.clone(), account.posters.clone());
                self.section =
                    Section::Continue(cx.new(|cx| ContinuePage::new(library, posters, cx)));
            }
            BrowseTarget::Catalog {
                addon,
                media_type,
                id,
            } => {
                account.discover.update(cx, |discover, cx| {
                    discover.show_catalog(*addon, media_type, id, cx);
                });
                self.section = Section::Discover;
            }
            BrowseTarget::Genre { media_type, genre } => {
                account.discover.update(cx, |discover, cx| {
                    discover.show_genre(media_type, genre.clone(), cx);
                });
                self.section = Section::Discover;
            }
        }
        cx.notify();
    }

    /// Every title opens and plays through here, so this is where an age limit holds.
    fn show_details(&mut self, open: OpenTitle, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        if !account.library.read(cx).is_limited() {
            return self.open_details(open, window, cx);
        }
        let library = account.library.clone();
        let check = library.update(cx, |library, cx| library.may_open(&open.item, cx));
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let verdict = check.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match verdict {
                    Ok(()) => this.open_details(open, window, cx),
                    Err(reason) => {
                        // The player waits for the title that does not come.
                        this.refuse(reason, window, cx);
                        // This may have replaced the check of the title below.
                        this.recheck_details(window, cx);
                    }
                }
            });
        });
    }

    /// Closes the open title if a changed age limit rules it out.
    fn recheck_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(details)) = (&self.page, self.details.clone()) else {
            return;
        };
        if !account.library.read(cx).is_limited() {
            return;
        }
        let item = details.read(cx).item();
        let library = account.library.clone();
        let check = library.update(cx, |library, cx| library.may_open(&item, cx));
        self.opening = cx.spawn_in(window, async move |this, cx| {
            if let Err(reason) = check.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.details = None;
                    this.refuse(reason, window, cx);
                });
            }
        });
    }

    fn refuse(&mut self, reason: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(player) = self.player.clone() {
            player.update(cx, |player, cx| player.close(window, cx));
        }
        if let Page::Home(_, account) = &self.page {
            let queue = account.queue.clone();
            queue.update(cx, |queue, cx| queue.show_notice(reason, cx));
        }
        cx.notify();
    }

    fn open_details(&mut self, open: OpenTitle, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (library, queue) = (account.library.clone(), account.queue.clone());
        let details = cx.new(|cx| Details::new(library, open, queue, window, cx));
        // A player on top keeps the keyboard.
        if self.player.is_none() {
            window.focus(&details.focus_handle(cx), cx);
        }
        cx.subscribe_in(&details, window, |this, _, event, window, cx| match event {
            DetailsEvent::Closed => {
                this.details = None;
                cx.notify();
            }
            DetailsEvent::Browse(target) => this.browse(target, cx),
            DetailsEvent::ManageAddons => {
                this.details = None;
                this.navigate(ADDONS, window, cx);
            }
            DetailsEvent::PickSource => {
                if let Some(player) = this.player.clone() {
                    player.update(cx, |player, cx| player.close(window, cx));
                }
            }
            DetailsEvent::Play(playback) => this.play_title(playback, window, cx),
        })
        .detach();
        self.details = Some(details);
        cx.notify();
    }

    fn play_title(&mut self, playback: &Playback, window: &mut Window, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(details)) = (&self.page, self.details.clone()) else {
            return;
        };
        let start = playback.source.start;
        // A guest starts where the host is.
        let led = account.party.read(cx).is_led(&playback.watching.video_id);
        if playback.asks && start >= 1. && !led {
            let answer = window.prompt(
                PromptLevel::Info,
                &format!("Continue from {}?", player::format_time(start)),
                None,
                &["Resume", "Start over", "Cancel"],
                cx,
            );
            let mut playback = playback.clone();
            playback.asks = false;
            cx.spawn_in(window, async move |this, cx| {
                let answer = answer.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    match answer {
                        Ok(0) => {}
                        Ok(1) => playback.source.start = 0.,
                        _ => return details.update(cx, |details, cx| details.player_closed(cx)),
                    }
                    this.play_title(&playback, window, cx);
                });
            })
            .detach();
            return;
        }
        let watching = &playback.watching;
        let mut source = playback.source.clone();
        let former = self.player.as_ref().filter(|_| playback.switched);
        if let Some(player) = former {
            source.start = player.read(cx).reached();
        }
        match &mut self.checkpoints {
            Some(checkpoints) if playback.switched => checkpoints.watching = watching.clone(),
            checkpoints => {
                *checkpoints = Some(Checkpoints {
                    watching: watching.clone(),
                    session: format!("gpui-{}", uuid::Uuid::new_v4()).into(),
                    sequence: 0,
                    saved_at: Instant::now(),
                    latest: None,
                })
            }
        }
        let title = format!("{}:{}", account.profile.id, watching.media_id);
        let extras = Extras {
            queue: account.queue.clone(),
            episodes: details.read(cx).episode_list(),
            sources: cx.new(|cx| SourceList::new(details.clone(), cx)),
            artwork: details.read(cx).artwork(),
            automatic: playback.automatic,
            fallback: playback.fallback,
            party: account.party.clone(),
            video_id: watching.video_id.clone(),
        };
        account.party.update(cx, |party, _| {
            party.set_playing(Some(Media::new(watching)));
        });
        let party = account.party.read(cx);
        if party.is_led(&watching.video_id) {
            // Not where this profile stopped, but where the host is.
            match party.target(&watching.video_id) {
                Some(target) => source.start = target.position,
                None if playback.switched => {}
                None => source.start = 0.,
            }
        }
        account.queue.update(cx, |queue, cx| {
            queue.started(&watching.media_id, &watching.video_id, cx)
        });
        self.play(source, Some((title, extras)), window, cx);
        if let (Some(player), Some(notice)) = (&self.player, playback.notice) {
            player.update(cx, |player, cx| player.show_notice(notice, cx));
        }
        self.update_up_next(cx);
        self.load_subtitles(watching, cx);
        self.load_segments(watching, cx);
    }

    /// `title` is the key that audio and subtitle languages are remembered
    /// under, and what the player offers besides the video.
    fn play(
        &mut self,
        mut source: video::Source,
        title: Option<(String, Extras)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The next video replaces this one in place.
        let mut was_fullscreen = window.is_fullscreen();
        if let Some(previous) = self.player.take() {
            previous.read(cx).hand_over(&mut source, cx);
            previous.update(cx, |player, _| player.stop());
            was_fullscreen = previous.read(cx).was_fullscreen;
        }
        self.queue_panel = None;
        let player = cx.new(|cx| PlayerView::new(&source, title, window, cx));
        cx.subscribe_in(&player, window, |this, _, event, window, cx| match event {
            PlayerEvent::Progress(progress) => this.record_progress(*progress, cx),
            PlayerEvent::Next => this.play_next(window, cx),
            PlayerEvent::PlayQueued(item) => {
                this.leave_video(cx);
                this.play_queued(item, window, cx);
            }
            PlayerEvent::WatchTogether => this.open_party_dialog(window, cx),
            PlayerEvent::Switch(source) => {
                let works = this.player.as_ref().is_some_and(|it| it.read(cx).works());
                if let Some(details) = this.details.clone() {
                    details.update(cx, |details, cx| details.switch_source(source, works, cx));
                }
            }
            PlayerEvent::PlayEpisode(picked) => {
                this.leave_video(cx);
                if let Some(details) = this.details.clone() {
                    details.update(cx, |details, cx| details.play_episode(picked, cx));
                }
            }
            PlayerEvent::Failed => {
                // After a failed switch, the position reached before it stays.
                this.checkpoints.take_if(|it| it.latest.is_none());
                if let Some(details) = this.details.clone() {
                    details.update(cx, |details, cx| details.source_failed(cx));
                }
            }
            PlayerEvent::Closed => this.close_player(window, cx),
        })
        .detach();
        player.update(cx, |player, cx| {
            player.was_fullscreen = was_fullscreen;
            player.start(source, window, cx);
        });
        self.player = Some(player);
        cx.notify();
    }

    fn update_up_next(&self, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(details), Some(player)) =
            (&self.page, &self.details, &self.player)
        else {
            return;
        };
        let up_next = details.read(cx).up_next(account.queue.read(cx).items());
        player.update(cx, |player, cx| player.set_up_next(up_next, cx));
    }

    /// Moves on to the queue, or else to the next episode. The current video
    /// counts as watched, as in the web player.
    fn play_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(details)) = (&self.page, self.details.clone()) else {
            return;
        };
        let items = account.queue.read(cx).items();
        let queued = details.read(cx).queued_next(items).cloned();
        if let Some(latest) = self.checkpoints.as_mut().and_then(|c| c.latest.as_mut()) {
            latest.position = latest.duration;
        }
        self.leave_video(cx);
        match queued {
            Some(item) => self.play_queued(&item, window, cx),
            None => details.update(cx, |details, cx| details.play_next_episode(cx)),
        }
    }

    /// Queued episodes of the open title play in place. Anything else opens
    /// under its own title. The player stays until the new video is found.
    fn play_queued(&mut self, item: &QueueItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(details) = &self.details
            && details.update(cx, |details, cx| details.play_queued(item, cx))
        {
            return;
        }
        let movie = item.media_type == "movie";
        let open = OpenTitle {
            item: CatalogItem {
                id: item.media_id.clone(),
                media_type: item.media_type.clone(),
                name: item.name.clone(),
                poster: item.poster.clone(),
                // An episode's picture is not the title's background.
                background: item.artwork.clone().filter(|_| movie),
                ..Default::default()
            },
            video_id: Some(item.video_id.clone()),
            start: Start::Automatic,
        };
        self.show_details(open, window, cx);
    }

    /// Opens what the host of the party plays, unless it is open already.
    fn open_shared(&mut self, media: &Media, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(player) = self.player.clone() {
            let checkpoints = self.checkpoints.as_ref();
            if checkpoints.is_some_and(|c| c.watching.video_id == media.video_id) {
                return;
            }
            player.update(cx, |player, cx| player.wait_for_next(cx));
            self.leave_video(cx);
        }
        self.party_dialog = None;
        self.play_queued(&media.queue_item(), window, cx);
    }

    fn open_party_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let (api, profile) = (account.api.clone(), account.profile.id.clone());
        let (party, beside) = (account.party.clone(), self.player.is_some());
        let dialog = cx.new(|cx| PartyDialog::new(api, profile, party, beside, cx));
        cx.subscribe_in(&dialog, window, |this, _, _, window, cx| {
            if let Some((_, Some(previous))) = this.party_dialog.take() {
                window.focus(&previous, cx);
            }
            cx.notify();
        })
        .detach();
        let previous = window.focused(cx);
        window.focus(&dialog.focus_handle(cx), cx);
        self.party_dialog = Some((dialog, previous));
        cx.notify();
    }

    /// Saves the position for the last time and shows it on the pages below.
    fn leave_video(&mut self, cx: &mut Context<Self>) {
        let saved = self.save_progress(cx);
        self.checkpoints = None;
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let library = account.library.clone();
        cx.spawn(async move |_, cx| {
            saved.await;
            library.update(cx, |library, cx| library.refresh(cx)).await;
        })
        .detach();
    }

    fn open_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Page::Home(_, account) = &self.page else {
            return;
        };
        let queue = account.queue.clone();
        let panel = cx.new(|cx| QueuePanel::new(queue, queue_panel::Style::Browse, cx));
        cx.subscribe_in(&panel, window, |this, _, event, window, cx| {
            this.queue_panel = None;
            if let QueueEvent::Play(item) = event {
                this.play_queued(item, window, cx);
            }
            cx.notify();
        })
        .detach();
        window.focus(&panel.focus_handle(cx), cx);
        self.queue_panel = Some(panel);
        cx.notify();
    }

    /// Offers subtitles from add-ons once they answer. Playback does not wait.
    fn load_subtitles(&self, watching: &Watching, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(player)) = (&self.page, &self.player) else {
            return;
        };
        let (addons, player) = (account.library.read(cx).addons(), player.downgrade());
        let (media_type, video_id) = (watching.media_type.clone(), watching.video_id.clone());
        cx.spawn(async move |_, cx| {
            let requests = addons
                .iter()
                .filter(|addon| addon.manifest.supports("subtitles", &media_type, &video_id))
                .map(|addon| addon.subtitles(&media_type, &video_id));
            let subtitles: Vec<_> = join_all(requests)
                .await
                .into_iter()
                .flat_map(Result::unwrap_or_default)
                .filter(|subtitle| is_playable_stream_url(Some(&subtitle.url)))
                .collect();
            let _ = player.update(cx, |player, cx| player.offer_subtitles(subtitles, cx));
        })
        .detach();
    }

    /// Finds out what can be skipped. Most titles have nothing.
    fn load_segments(&self, watching: &Watching, cx: &mut Context<Self>) {
        let (Page::Home(_, account), Some(player)) = (&self.page, &self.player) else {
            return;
        };
        if !preferences::get().skip_segments {
            return;
        }
        let Some(query) = skip::query(&watching.media_id, watching.season, watching.episode) else {
            return;
        };
        let (api, player) = (account.api.clone(), player.downgrade());
        cx.spawn(async move |_, cx| match api.skip_segments(&query).await {
            Ok(segments) => {
                let _ = player.update(cx, |player, cx| player.set_segments(segments, cx));
            }
            Err(error) => eprintln!("could not look up what can be skipped: {error:#}"),
        })
        .detach();
    }

    fn record_progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        let Some(checkpoints) = &mut self.checkpoints else {
            return;
        };
        if progress.duration <= 0. {
            return;
        }
        let paused = progress.paused && checkpoints.latest.is_some_and(|latest| !latest.paused);
        checkpoints.latest = Some(progress);
        if paused || checkpoints.saved_at.elapsed() >= SAVE_EVERY {
            self.save_progress(cx).detach();
        }
    }

    /// Resolves once the server has the latest position.
    fn save_progress(&mut self, cx: &mut Context<Self>) -> gpui::Task<()> {
        let (Page::Home(_, account), Some(checkpoints)) = (&self.page, &mut self.checkpoints)
        else {
            return gpui::Task::ready(());
        };
        let Some(latest) = checkpoints.latest else {
            return gpui::Task::ready(());
        };
        checkpoints.sequence += 1;
        checkpoints.saved_at = Instant::now();
        let ms = |seconds: f64| (seconds * 1000.).round() as i64;
        let (position_ms, duration_ms) = (ms(latest.position), ms(latest.duration));
        let checkpoint = Checkpoint {
            position_ms,
            duration_ms,
            watched: is_playback_complete(position_ms, duration_ms),
            session: checkpoints.session.clone(),
            sequence: checkpoints.sequence,
        };
        let (account, watching) = (account.clone(), checkpoints.watching.clone());
        cx.spawn(async move |_, _| {
            let saved = account
                .api
                .save_progress(&account.profile.id, watching, checkpoint)
                .await;
            if let Err(error) = saved {
                eprintln!("could not save progress: {error:#}");
            }
        })
    }

    fn close_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.player = None;
        if !matches!(self.page, Page::Home(..)) {
            window.remove_window();
            return;
        }
        self.leave_video(cx);
        if let Page::Home(_, account) = &self.page {
            let party = account.party.clone();
            party.update(cx, |party, _| party.set_playing(None));
        }
        if let Some(details) = &self.details {
            window.focus(&details.focus_handle(cx), cx);
            details.update(cx, |details, cx| details.player_closed(cx));
        }
        cx.notify();
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let api = match &self.page {
            Page::Home(_, account) => Some(&account.api),
            Page::Household(_, api) | Page::Locked(_, api) => Some(api),
            _ => None,
        };
        if let Some(api) = api {
            let request = api.clone().sign_out();
            cx.spawn(async move |_, _| {
                if let Err(error) = request.await {
                    eprintln!("the server did not end the session: {error:#}");
                }
            })
            .detach();
        }
        Session::forget();
        answers::forget();
        self.section = Section::Home;
        self.details = None;
        self.queue_panel = None;
        self.party_dialog = None;
        self.close_profile_menu(cx);
        self.show_sign_in(None, window, cx);
    }

    fn shell(
        &self,
        home: &Entity<Home>,
        account: &Account,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let fullscreen = if window.is_fullscreen() {
            ("minimize", "Exit fullscreen")
        } else {
            ("maximize", "Enter fullscreen")
        };
        let header_button = |id: &'static str, glyph: &'static str| {
            div()
                .id(id)
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .hover(|button| button.bg(theme::zinc_900()))
                .child(icon(glyph, px(18.)).text_color(theme::zinc_400()))
        };
        let queued = account.queue.read(cx).items().len();
        let searching = account.search.read(cx).is_open(cx);
        let is_owner = account.updates.read(cx).is_owner();
        let header = div()
            .h(px(64.))
            .flex_none()
            .px(px(22.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(alpha(theme::white(), 0.1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(18.))
                    .font_weight(theme::SEMIBOLD)
                    .child(theme::mark(px(32.)))
                    .child("conduit"),
            )
            .child(
                div().flex_1().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(px(576.))
                        .child(account.search.read(cx).field.clone()),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    // macOS has its own, in the title bar.
                    .when(!cfg!(target_os = "macos"), |buttons| {
                        buttons.child(
                            header_button("fullscreen", fullscreen.0)
                                .tooltip(theme::tip(fullscreen.1))
                                .on_press(|_, window, _| window.toggle_fullscreen()),
                        )
                    })
                    .children((queued > 0).then(|| {
                        div()
                            .id("open-queue")
                            .size(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(12.))
                            .cursor_pointer()
                            .hover(|button| button.bg(theme::zinc_900()))
                            .on_press(
                                cx.listener(|this, _, window, cx| this.open_queue(window, cx)),
                            )
                            .child(queue_panel::queue_icon(queued, 18., theme::zinc_400()))
                    }))
                    .child({
                        let active = account.party.read(cx).status().is_some();
                        party_dialog::button(active).on_press(
                            cx.listener(|this, _, window, cx| this.open_party_dialog(window, cx)),
                        )
                    })
                    .child(
                        profiles::trigger(&account.profile, self.profile_menu.is_some()).on_press(
                            cx.listener(|this, _, window, cx| this.open_profile_menu(window, cx)),
                        ),
                    )
                    .children(is_owner.then(|| {
                        let address = format!("{}/admin", account.api.server());
                        header_button("administration", "shield")
                            .tooltip(theme::tip("Instance administration"))
                            .on_press(move |_, _, cx| cx.open_url(&address))
                    })),
            );
        let outdated = account.updates.read(cx).server_is_outdated().then(|| {
            let details = div()
                .id("server-outdated")
                .on_press(cx.listener(|this, _, window, cx| this.navigate(UPDATES, window, cx)));
            updates::outdated_banner(details)
        });
        let hovered = self.hovered;
        let entry = |name: &'static str, label: &'static str, selected: bool| {
            let (glyph, fill) = if selected {
                (theme::amber_300(), alpha(theme::amber_400(), 0.15))
            } else {
                (theme::zinc_400(), alpha(theme::zinc_900(), 0.))
            };
            div()
                .id(name)
                .relative()
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .bg(fill)
                .when(!selected, |entry| {
                    entry.hover(|entry| entry.bg(theme::zinc_900()))
                })
                .child(icon(name, px(20.)).text_color(glyph))
                .on_hover(cx.listener(move |this, hovered, _, cx| {
                    if *hovered {
                        this.hovered = Some(name);
                    } else if this.hovered == Some(name) {
                        this.hovered = None;
                    }
                    cx.notify();
                }))
                .children((hovered == Some(name)).then(|| {
                    deferred(
                        div()
                            .absolute()
                            .left(px(54.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme::zinc_700())
                            .bg(theme::zinc_900())
                            .shadow_xl()
                            .whitespace_nowrap()
                            .text_size(px(11.))
                            .font_weight(theme::MEDIUM)
                            .text_color(theme::zinc_100())
                            .child(label),
                    )
                }))
        };
        let update_count = account.updates.read(cx).count(cx);
        let shown = (!searching).then(|| self.section.index());
        let sections = SECTIONS.iter().enumerate().map(|(index, (name, label))| {
            let count = if index == UPDATES { update_count } else { 0 };
            entry(name, label, shown == Some(index))
                .children((count > 0).then(|| {
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .text_size(px(10.))
                        .line_height(px(15.))
                        .text_color(theme::white())
                        .child(count.to_string())
                }))
                .on_press(cx.listener(move |this, _, window, cx| this.navigate(index, window, cx)))
        });
        let sidebar = div()
            .w(px(theme::SIDEBAR))
            .flex_none()
            .py(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .border_r_1()
            .border_color(theme::zinc_800())
            .children(sections);
        let content =
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(sidebar)
                .child(div().flex_1().min_w_0().map(|page| {
                    if searching {
                        return page.child(account.search.clone());
                    }
                    match &self.section {
                        Section::Home => page.child(home.clone()),
                        Section::Continue(titles) => page.child(titles.clone()),
                        Section::Discover => page.child(account.discover.clone()),
                        Section::Library(library) => page.child(library.clone()),
                        Section::Calendar(calendar) => page.child(calendar.clone()),
                        Section::Addons(addons) => page.child(addons.clone()),
                        Section::Updates => page.child(account.updates.clone()),
                        Section::Settings(settings) => page.child(settings.clone()),
                    }
                }));
        let drawer = self.queue_panel.clone().map(|panel| {
            div()
                .absolute()
                .top(px(64.))
                .bottom_0()
                .left_0()
                .right_0()
                .occlude()
                .bg(alpha(theme::black(), 0.5))
                .child(
                    div()
                        .id("queue-backdrop")
                        .absolute()
                        .inset_0()
                        .on_press(cx.listener(|this, _, _, cx| {
                            this.queue_panel = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(400.))
                        .occlude()
                        .border_l_1()
                        .border_color(theme::zinc_800())
                        .bg(theme::zinc_950())
                        .shadow_2xl()
                        .child(panel),
                )
        });
        // Below its button, which has the administration beside it.
        let right = if is_owner { 78. } else { 22. };
        let profile_menu = self.profile_menu.clone().map(|menu| {
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_profile_menu(cx)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(62.))
                        .bottom(px(8.))
                        .right(px(right))
                        .child(menu),
                )
        });
        let dialog = self
            .create_profile
            .clone()
            .map(|dialog| div().absolute().inset_0().occlude().child(dialog));
        let add_to_collection = self
            .add_to_collection
            .clone()
            .map(|dialog| div().absolute().inset_0().occlude().child(dialog));
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::background())
            .child(header)
            .children(outdated)
            .child(content)
            .children(drawer)
            .children(profile_menu)
            .children(dialog)
            .children(add_to_collection)
    }

    /// What the queue last had to say: at the bottom, or below the player's title.
    fn notice(&self, window: &Window, cx: &App) -> Option<Div> {
        let Page::Home(_, account) = &self.page else {
            return None;
        };
        let notice = queue_panel::notice(account.queue.read(cx).notice()?);
        let place = div().absolute();
        Some(if self.player.is_some() {
            let top = px(player::BELOW_TITLE * player::zoom(window));
            place.left(px(24.)).top(top).child(notice)
        } else {
            place
                .bottom(px(24.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(notice)
        })
    }
}

impl Render for Conduit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        zoom::begin_frame(window);
        focus::begin_frame(cx);
        let page = if let Some(player) = &self.player {
            player.clone().into_any_element()
        } else if let Some(details) = &self.details {
            details.clone().into_any_element()
        } else {
            match &self.page {
                Page::Loading => div().size_full().bg(theme::background()).into_any_element(),
                Page::SignIn(form) => form.clone().into_any_element(),
                Page::Household(page, _) => page.clone().into_any_element(),
                Page::Locked(page, _) => page.clone().into_any_element(),
                Page::Home(home, account) => {
                    self.shell(home, account, window, cx).into_any_element()
                }
            }
        };
        let page = div()
            .size_full()
            .relative()
            .capture_any_mouse_down(|_, _, _| up_next::note_input())
            .child(page)
            .children(self.notice(window, cx))
            .children(
                self.party_dialog
                    .clone()
                    .map(|(dialog, _)| div().absolute().inset_0().child(dialog)),
            )
            .children(addon_source::layer(cx))
            .children(menu::layer(window, cx))
            .child(wheel::layer());
        chrome::frame(page, window)
    }
}

/// What the app opens with.
enum Opening {
    File(String),
    Account(Api, Task<Result<Option<Loaded>>>),
    SignIn,
}

impl Opening {
    /// Runs before the window opens: the server can answer while the graphics
    /// driver starts.
    fn new(file: Option<String>, cx: &App) -> Self {
        if let Some(url) = file {
            return Self::File(url);
        }
        let Some(session) = Session::load() else {
            return Self::SignIn;
        };
        // Signing out stays on this server.
        server::choose(&session.server);
        let api = Api::new(session);
        let account = cx.background_spawn(load_account(api.clone(), None));
        Self::Account(api, account)
    }
}

/// The household's accounts, the open profile and its add-ons.
type Loaded = (Arc<Accounts>, Arc<Profile>, Arc<[Addon]>);

/// The wanted profile, or the one that was open last. `None` without a profile.
async fn load_account(api: Api, wanted: Option<String>) -> Result<Option<Loaded>> {
    let accounts = Arc::new(api.accounts().await?);
    let wanted = wanted.or_else(profiles::last);
    let Some(profile) = profiles::choose(&accounts.profiles, wanted.as_deref()).cloned() else {
        return Ok(None);
    };
    let addons = api.addons(&profile.id).await?.into();
    Ok(Some((accounts, Arc::new(profile), addons)))
}

fn enabled(addons: &[Addon]) -> Arc<[Addon]> {
    let enabled = addons.iter().filter(|addon| addon.enabled);
    enabled.cloned().collect()
}

/// Checks for a display and undoes the dev shell's library path.
#[cfg(target_os = "linux")]
fn prepare_linux() {
    // Without a display GPUI opens an invisible window and runs forever.
    if gpui::guess_compositor() == "headless" {
        eprintln!(
            "No display found: WAYLAND_DISPLAY is not set in this terminal.\n\
             Run this from a terminal on your desktop, or put WAYLAND_DISPLAY=wayland-0 before the command."
        );
        std::process::exit(1);
    }
    // The dev shell's libraries are for this app, which has read the variable by
    // now. A browser it opens for sign-in must use its own.
    // SAFETY: no other thread has started yet.
    unsafe { std::env::remove_var("LD_LIBRARY_PATH") };
}

/// The app opens no console. Started from one, it writes there.
#[cfg(windows)]
fn attach_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // Fails when there is none.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// The taskbar puts the window with a pinned shortcut of the same name, such as
/// one from the Electron version.
#[cfg(windows)]
fn name_process() {
    use windows::{Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID, core::HSTRING};
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) };
}

fn main() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    memory::set_up();
    #[cfg(target_os = "linux")]
    prepare_linux();
    #[cfg(windows)]
    {
        attach_console();
        name_process();
    }
    let file = std::env::args().nth(1).map(|path| {
        // Not `canonicalize`: its `\\?\` paths on Windows are not for display.
        match std::path::absolute(&path) {
            Ok(absolute) if absolute.exists() => absolute.to_string_lossy().into_owned(),
            _ => path,
        }
    });
    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx: &mut App| {
            theme::load_fonts(cx).expect("bundled fonts");
            motion::follow_system(cx);
            input::bind_keys(cx);
            zoom::bind_keys(cx);
            #[cfg(target_os = "macos")]
            app_menu::install(cx);
            player::bind_keys(cx);
            details::bind_keys(cx);
            queue_panel::bind_keys(cx);
            menu::bind_keys(cx);
            prompt::install(cx);
            cx.intercept_keystrokes(|event, window, cx| {
                let modifiers = event.keystroke.modifiers;
                // The player sends an empty key to hide the mouse cursor.
                if !event.keystroke.key.is_empty() {
                    up_next::note_input();
                }
                let shift = gpui::Modifiers::shift();
                if event.keystroke.key == "tab" && (!modifiers.modified() || modifiers == shift) {
                    focus::step(modifiers.shift, window, cx);
                    cx.stop_propagation();
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let start = Opening::new(file, cx);
            let bounds = Bounds::centered(None, size(gpui::px(1280.), gpui::px(800.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(chrome::TITLE.into()),
                        // `chrome` draws it on macOS, below the system's buttons.
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: Some(chrome::TRAFFIC_LIGHTS),
                    }),
                    app_owns_titlebar_drag: true,
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(gpui::px(900.), gpui::px(560.))),
                    app_id: Some(APP_ID.into()),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Conduit::new(start, window, cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
