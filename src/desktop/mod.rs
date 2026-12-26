use crate::desktop::i18n::{msg, tr};
mod appearance;
mod artwork;
mod catalog;
mod columns;
mod controls;
mod dialogs;
mod filters;
mod help;
mod i18n;
mod instrumental;
mod karaoke;
mod library;
mod listening;
mod mcp;
mod windows;
pub(crate) use mcp::run_stdio as run_mcp;
mod mcp_export;
mod mcp_tools;
#[cfg(not(any(windows, target_os = "macos")))]
mod media_keys;
#[cfg(windows)]
#[path = "media_keys_windows.rs"]
mod media_keys;
mod meters;
mod playback;
mod playlist_edit;
mod playlist_file;
mod preferences;
mod session;
mod shuffle;
pub(crate) mod sources;
mod view;
mod waveform;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, TextureHandle, TextureOptions, Ui};

use crate::Result;
use appearance::{SystemPalettes, Theme};
use catalog::{Cache, Catalog};
use columns::{ArtistAlbumOrder, ColumnContext, TrackOrder};
use filters::{PlaylistFacets, PlaylistFilters, QualityFilter};
pub(crate) use library::TrackSource;
use library::{Artwork, CoverKey, Details, Folder, Item, PAGE_SIZE, Page, Query, Server, Track};
use playback::{Playback, Settings};
use preferences::{
    Folders, InterfacePreferences, MIN_WINDOW_SIZE, NavigationSection, PlaybackModes, Preferences,
};
use session::{ListeningSession, Program};
use shuffle::{Selection as ShuffleSelection, Shuffle};

const SYNC_INTERVAL: Duration = Duration::from_secs(15 * 60);

struct SyncFailure {
    message: String,
    retry_at: Option<Instant>,
}

impl SyncFailure {
    fn new(error: Box<dyn std::error::Error>) -> Self {
        Self {
            retry_at: crate::source::transient_error(error.as_ref())
                .then(|| Instant::now() + Duration::from_secs(60)),
            message: error.to_string(),
        }
    }
}

pub fn run() -> Result<()> {
    let icon = Arc::new(eframe::icon_data::from_png_bytes(include_bytes!(
        "../../assets/rumby.png"
    ))?);
    let preferences = Preferences::load_desktop();
    let viewport = preferences
        .as_ref()
        .map(|p| &p.interface)
        .unwrap_or(&InterfacePreferences::default())
        .player_viewport();
    let options = eframe::NativeOptions {
        // Glow applies identical screen-space noise to each translucent
        // fragment. It accumulates into a diagonal weave in smoke and beams.
        dithering: false,
        viewport: viewport.with_app_id("Rumby").with_icon(icon.clone()),
        ..Default::default()
    };
    eframe::run_native(
        "Rumby",
        options,
        Box::new(move |cc| {
            appearance::install_fonts(&cc.egui_ctx);
            let app_icon = cc.egui_ctx.load_texture(
                "Icône Rumby",
                egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                ),
                TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            );
            #[cfg(windows)]
            let native_window = {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                match cc.window_handle()?.as_raw() {
                    RawWindowHandle::Win32(handle) => handle.hwnd.get(),
                    _ => return Err("Fenêtre Windows introuvable.".into()),
                }
            };
            Ok(Box::new(DesktopApp::new(
                &cc.egui_ctx,
                app_icon,
                preferences,
                #[cfg(windows)]
                native_window,
            )?))
        }),
    )?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
enum Tab {
    #[default]
    Library,
    Playlists,
    Queue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum LibraryView {
    #[default]
    Tracks,
    Artists,
    Albums,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Artists,
    Albums,
    Tracks,
    Playlists,
    PlaylistTracks,
}

#[derive(Default)]
struct Listing {
    items: Vec<Item>,
    total: Option<usize>,
    more: bool,
    loading: bool,
    version: u64,
    reset_version: u64,
    error: Option<String>,
    order: Option<(TrackOrder, Arc<[usize]>)>,
    album_order: Option<(ArtistAlbumOrder, Arc<[usize]>)>,
    active: Option<(u64, Option<usize>)>,
    facets: PlaylistFacets,
    qualities: Vec<QualityFilter>,
}

#[derive(Default)]
struct Selection {
    scope: Option<egui::Id>,
    indices: BTreeSet<usize>,
    anchor: Option<usize>,
    extending: bool,
}

impl Selection {
    fn enter(&mut self, scope: egui::Id) {
        if self.scope != Some(scope) {
            self.clear();
            self.scope = Some(scope);
        }
    }

    fn clear(&mut self) {
        self.indices.clear();
        self.anchor = None;
        self.extending = false;
    }

    fn click(&mut self, index: usize, order: Option<&[usize]>, modifiers: egui::Modifiers) {
        let extend = modifiers.command || modifiers.ctrl;
        self.extending = extend || modifiers.shift;
        if modifiers.shift
            && let Some(anchor) = self.anchor
        {
            if !extend {
                self.indices.clear();
            }
            if let Some(order) = order {
                let start = order.iter().position(|&item| item == anchor);
                let end = order.iter().position(|&item| item == index);
                if let Some((start, end)) = start.zip(end) {
                    self.indices.extend(&order[start.min(end)..=start.max(end)]);
                    return;
                }
            } else {
                self.indices.extend(anchor.min(index)..=anchor.max(index));
                return;
            }
        }
        self.anchor = Some(index);
        if extend {
            if !self.indices.remove(&index) {
                self.indices.insert(index);
            }
        } else {
            self.indices.clear();
            self.indices.insert(index);
        }
    }

    fn context(&mut self, index: usize) {
        if !self.indices.contains(&index) {
            self.click(index, None, egui::Modifiers::NONE);
        }
        self.extending = true;
    }

    fn ordered(&self, order: Option<&[usize]>) -> Vec<usize> {
        if let Some(order) = order {
            order
                .iter()
                .copied()
                .filter(|index| self.indices.contains(index))
                .collect()
        } else {
            self.indices.iter().copied().collect()
        }
    }

    fn pop_front(&mut self) {
        self.indices = self
            .indices
            .iter()
            .filter_map(|index| index.checked_sub(1))
            .collect();
        self.anchor = self.anchor.and_then(|index| index.checked_sub(1));
    }
}

struct ListingPage {
    page: Page,
    qualities: Vec<QualityFilter>,
}

impl ListingPage {
    fn new(slot: Slot, mut page: Page, quality: Option<QualityFilter>) -> Self {
        let qualities = if slot == Slot::Tracks {
            QualityFilter::options(&page.items)
        } else {
            Vec::new()
        };
        if let Some(quality) = quality {
            page.items.retain(|item| quality.matches(item));
            page.total_record_count = Some(page.items.len());
        }
        Self { page, qualities }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

enum Message {
    LocalIndexed(String, sources::local::Job, Vec<sources::Entry>),
    Local(
        String,
        sources::local::Job,
        std::result::Result<Vec<sources::Entry>, String>,
    ),
    ServerPlaylists(u64, String, Vec<sources::ServerPlaylist>),
    SourceCached(u64, String, Vec<sources::Entry>),
    Source(
        u64,
        String,
        std::result::Result<Vec<sources::Entry>, SyncFailure>,
    ),
    Instrumental(
        std::sync::Weak<std::sync::atomic::AtomicUsize>,
        std::result::Result<PathBuf, String>,
    ),
    PlaybackChanged,
    Shutdown,
    #[cfg(not(target_os = "macos"))]
    MediaKey(media_keys::Action),
    Mcp(mcp::Call),
    McpCompleted(Box<mcp_tools::Completed>),
    McpExport(std::result::Result<Option<PathBuf>, String>),
    Connection(u64, std::result::Result<Server, SyncFailure>),
    Folders(u64, std::result::Result<Vec<Folder>, String>),
    PlaylistEdited(playlist_edit::Completed),
    PlaylistFile(
        Option<String>,
        std::result::Result<Option<playlist_file::Outcome>, String>,
    ),
    Cached(Cache, std::result::Result<Option<Catalog>, String>),
    Catalog(u64, Arc<Catalog>),
    SyncProgress(u64, String),
    SyncFinished(u64, std::result::Result<(), SyncFailure>),
    Page(Slot, u64, std::result::Result<ListingPage, String>),
    Details(u64, Details),
    LargeCover(u64, Option<egui::ColorImage>),
    PlayingCover(u64, Option<egui::ColorImage>),
    SelectionCover(u64, Option<egui::ColorImage>),
    GridCover(u64, CoverKey, Option<egui::ColorImage>),
    SelectionInfo(u64, std::result::Result<serde_json::Value, String>),
    #[cfg(not(windows))]
    Outputs(std::result::Result<Vec<(String, String)>, String>),
    #[cfg(windows)]
    WindowsOutputs(
        crate::audio::windows::Backend,
        std::result::Result<Vec<(String, String)>, String>,
    ),
    Files(std::result::Result<Vec<PathBuf>, String>),
}

#[derive(Default)]
struct FolderPicker {
    draft: Option<Folders>,
    path: Vec<Folder>,
    contents: Option<std::result::Result<Vec<Folder>, String>>,
    version: u64,
}

#[derive(Clone, Copy, PartialEq, Hash)]
enum SettingsPage {
    General,
    Sources,
    Appearance,
    Karaoke,
}

impl SettingsPage {
    fn at_startup(configs: &[sources::Config]) -> Option<Self> {
        // Disabled and offline sources are configured, too.
        configs.is_empty().then_some(Self::Sources)
    }
}

#[test]
fn startup_only_requests_setup_for_an_empty_source_list() {
    assert!(SettingsPage::at_startup(&[]).is_some_and(|p| p == SettingsPage::Sources));
    for enabled in [true, false] {
        let config =
            serde_json::from_value(serde_json::json!({"enabled": enabled, "name": "Music"}))
                .unwrap();
        assert!(SettingsPage::at_startup(&[config]).is_none());
    }
}

struct Desktop {
    app_icon: TextureHandle,
    send: Sender<Message>,
    server: Option<Server>,
    emby_account: Option<String>,
    emby_folders: BTreeMap<String, Folders>,
    folder_picker: FolderPicker,
    cache: Option<Cache>,
    catalog: Option<Arc<Catalog>>,
    sync_version: u64,
    sync_cancel: Option<Arc<AtomicBool>>,
    next_sync: Option<Instant>,
    sync_note: Option<String>,
    catalog_id: Option<String>,
    connection_version: u64,
    settings_open: bool,
    info_page: Option<help::Page>,
    sources: sources::Sources,
    settings_page: SettingsPage,
    draft_karaoke: karaoke::Settings,
    draft_theme: Theme,
    draft_language: i18n::Language,
    system_palettes: SystemPalettes,
    connection_error: Option<String>,
    connecting: bool,
    preferences_error: Option<String>,
    settings: Settings,
    draft_audio: Settings,
    mcp_settings: mcp::Settings,
    mcp_listener: Option<mcp::Listener>,
    mcp_error: Option<String>,
    mcp_export: mcp_export::Status,
    playlist_edits: HashMap<String, u64>,
    playlist_dialog: Option<playlist_edit::Dialog>,
    playlist_busy: bool,
    playlist_feedback: Option<std::result::Result<String, String>>,
    outputs: Vec<(String, String)>,
    output_error: Option<String>,
    choosing_files: bool,
    listings: [Listing; 5],
    tab: Tab,
    tab_behind_queue: Tab,
    library_view: LibraryView,
    pending_grid_item: Option<(egui::Id, f64, Item)>,
    album_selection: Selection,
    artist: Option<Item>,
    album: Option<Item>,
    playlist: Option<Item>,
    playlist_filters: PlaylistFilters,
    playlist_search_input: String,
    search_input: String,
    search: String,
    selection: Selection,
    pending_playlist: Option<String>,
    artist_search: String,
    album_search: String,
    genres: Vec<String>,
    years: Vec<u32>,
    genre: Option<String>,
    year: Option<u32>,
    quality: Option<QualityFilter>,
    grid_cover_version: u64,
    grid_covers: HashMap<CoverKey, Option<TextureHandle>>,
    grid_pending: HashSet<CoverKey>,
    grid_order: VecDeque<CoverKey>,
    interface: InterfacePreferences,
    save_interface_at: Option<Instant>,
    pending_resize: Option<windows::PendingResize>,

    queue: VecDeque<Track>,
    program: Program,
    shuffle: Shuffle,
    waiting_for_shuffle: bool,
    forward: Vec<Track>,
    listening: listening::Listening,
    history: Vec<Track>,
    current: Option<Track>,
    follow_playing: bool,
    detail_version: u64,
    selection_cover: Option<TextureHandle>,
    selection_key: Option<(String, Option<CoverKey>)>,
    selection_info: Option<serde_json::Value>,
    selection_error: Option<String>,
    artist_tracks: bool,
    playback_modes: PlaybackModes,
    startup_session: Option<ListeningSession>,
    selection_cover_version: u64,
    cover: Option<TextureHandle>,
    playing_artwork: Option<Artwork>,
    requested_playing_cover: bool,
    artwork_window: Option<artwork::ArtworkWindow>,
    artwork_version: u64,
    lyric_line: Option<usize>,
    instrumental: instrumental::Mode,
    karaoke: karaoke::Karaoke,
    playback: Playback,
    analysis: waveform::TrackAnalysis,
    #[cfg(not(any(windows, target_os = "macos")))]
    media_keys: Option<media_keys::MediaKeys>,
    pending_seek: Option<f64>,
    error: Option<String>,
}

impl Desktop {
    fn new(
        ctx: &Context,
        app_icon: TextureHandle,
        preferences: Result<Preferences>,
        send: Sender<Message>,
    ) -> Self {
        let (preferences, preferences_error) = match preferences {
            Ok(preferences) => (preferences, None),
            Err(err) => (
                Preferences::default(),
                Some(msg!("Réglages illisibles · {err}", [err])),
            ),
        };
        let startup_session = ListeningSession::load()
            .inspect_err(|error| eprintln!("Session de lecture Rumby · {error}"))
            .unwrap_or_default();
        #[cfg(not(any(windows, target_os = "macos")))]
        let media_keys = media_keys::MediaKeys::start(send.clone());
        let system_palettes = SystemPalettes::load();
        let draft_language = preferences.interface.language;
        draft_language.activate();
        let draft_theme = preferences.interface.theme;
        appearance::apply(ctx, draft_theme.palette(&system_palettes));
        let mut desktop = Self {
            app_icon,
            send,
            server: None,
            emby_account: None,
            emby_folders: preferences.emby_folders,
            folder_picker: FolderPicker::default(),
            cache: None,
            catalog: None,
            sync_version: 0,
            sync_cancel: None,
            next_sync: None,
            sync_note: None,
            catalog_id: preferences.catalog_id,
            connection_version: 0,
            settings_open: false,
            info_page: None,
            sources: sources::Sources::new(preferences.sources),
            settings_page: SettingsPage::General,
            draft_karaoke: preferences.interface.karaoke,
            draft_theme,
            draft_language,
            system_palettes,
            connection_error: None,
            connecting: false,
            preferences_error,
            draft_audio: preferences.audio.clone(),
            settings: preferences.audio,
            mcp_settings: preferences.mcp,
            mcp_listener: None,
            mcp_error: None,
            mcp_export: mcp_export::Status::default(),
            playlist_edits: HashMap::new(),
            playlist_dialog: None,
            playlist_busy: false,
            playlist_feedback: None,
            outputs: Vec::new(),
            output_error: None,
            choosing_files: false,
            listings: Default::default(),
            tab: Tab::Library,
            tab_behind_queue: Tab::Library,
            library_view: LibraryView::default(),
            pending_grid_item: None,
            album_selection: Selection::default(),
            artist: None,
            album: None,
            playlist: None,
            playlist_filters: PlaylistFilters::default(),
            playlist_search_input: String::new(),
            search_input: String::new(),
            search: String::new(),
            selection: Selection::default(),
            pending_playlist: None,
            artist_search: String::new(),
            album_search: String::new(),
            genres: Vec::new(),
            years: Vec::new(),
            genre: None,
            year: None,
            quality: None,
            grid_cover_version: 0,
            grid_covers: HashMap::new(),
            grid_pending: HashSet::new(),
            grid_order: VecDeque::new(),
            interface: preferences.interface,
            save_interface_at: None,
            pending_resize: None,

            queue: VecDeque::new(),
            program: Program::default(),
            shuffle: Shuffle::default(),
            waiting_for_shuffle: false,
            forward: Vec::new(),
            listening: listening::Listening::load(),
            history: Vec::new(),
            current: None,
            follow_playing: false,
            detail_version: 0,
            selection_cover: None,
            selection_key: None,
            selection_info: None,
            selection_error: None,
            artist_tracks: false,
            playback_modes: preferences.playback_modes,
            startup_session: Some(startup_session),
            selection_cover_version: 0,
            cover: None,
            playing_artwork: None,
            requested_playing_cover: false,
            artwork_window: None,
            artwork_version: 0,
            lyric_line: None,
            instrumental: instrumental::Mode::Original,
            karaoke: karaoke::Karaoke::default(),
            playback: Playback::new(ctx),
            analysis: waveform::TrackAnalysis::default(),
            #[cfg(not(any(windows, target_os = "macos")))]
            media_keys,
            pending_seek: None,
            error: None,
        };
        if desktop.mcp_settings.enabled {
            desktop.set_mcp_enabled(true, ctx);
        }
        desktop.refresh_outputs(ctx);
        desktop.sources.cache = Cache::shared(desktop.catalog_id.as_deref()).ok();
        let resume = desktop.startup_session.as_ref().and_then(|session| {
            desktop.sources.emby_servers().find_map(|(config, server)| {
                (session.library_source.as_ref() == Some(&config.key())
                    || session.emby_account.as_ref() == Some(&server.account_key()))
                .then_some(server)
            })
        });
        if let Some(server) = resume {
            desktop.select_library(server, ctx);
        }
        desktop.refresh_sources(ctx);
        if let Some(page) = SettingsPage::at_startup(&desktop.sources.configs) {
            desktop.settings_page = page;
            desktop.open_settings(ctx);
        }
        desktop
    }

    fn background(&self, ctx: &Context, action: impl FnOnce() -> Message + Send + 'static) {
        let send = self.send.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = send.send(action());
            ctx.request_repaint();
        });
    }

    fn refresh_outputs(&self, ctx: &Context) {
        #[cfg(not(windows))]
        self.background(ctx, || {
            Message::Outputs(playback::outputs().map_err(|err| err.to_string()))
        });
        #[cfg(windows)]
        {
            let backend = if self.settings_open {
                self.draft_audio.backend
            } else {
                self.settings.backend
            };
            self.background(ctx, move || {
                Message::WindowsOutputs(
                    backend,
                    crate::audio::windows::outputs(backend).map_err(|err| err.to_string()),
                )
            });
        }
    }

    fn listing(&self, slot: Slot) -> &Listing {
        &self.listings[slot as usize]
    }

    fn listing_query(&self, slot: Slot) -> Option<Query> {
        let id = |item: &Option<Item>| item.as_ref().map(|item| item.id.clone());
        Some(match slot {
            Slot::Artists => Query::Artists,
            Slot::Albums => Query::Albums(id(&self.artist)),
            Slot::Tracks => Query::Tracks {
                artist: id(&self.artist),
                album: id(&self.album),
                search: self.search.clone(),
                genre: self.genre.clone(),
                year: self.year,
                quality: self.quality,
            },
            Slot::Playlists => Query::Playlists,
            Slot::PlaylistTracks => Query::Playlist(id(&self.playlist)?),
        })
    }

    fn load(&mut self, slot: Slot, reset: bool, ctx: &Context) {
        let server = self.server.clone();
        let catalog = self.library_catalog().cloned();
        let scoped = self.active_folders().is_some();
        let Some(mut query) = self.listing_query(slot) else {
            return;
        };
        let personal = match &query {
            Query::Playlist(id) => self.personal_query(id),
            _ => None,
        };
        if (server.is_none() || scoped) && catalog.is_none() && personal.is_none() {
            return;
        }
        let quality = match &mut query {
            Query::Tracks { quality, .. } => quality.take(),
            _ => None,
        };
        let all_tracks = slot == Slot::Tracks
            && (quality.is_some()
                || self
                    .interface
                    .navigation_sections
                    .contains(&NavigationSection::Quality));
        let refresh_playlist = match &query {
            Query::Playlists => !self.playlist_edits.is_empty(),
            Query::Playlist(id) => self.playlist_edits.contains_key(id),
            _ => false,
        };
        let listing = &mut self.listings[slot as usize];
        if reset {
            if personal.is_none()
                && matches!(slot, Slot::Tracks | Slot::PlaylistTracks)
                && self.playback_modes.shuffle
            {
                self.forward.clear();
            }
            listing.items.clear();
            listing.album_order = None;
            listing.total = None;
            listing.more = false;
            listing.order = None;
            listing.active = None;
            listing.facets = PlaylistFacets::default();
            listing.qualities.clear();
            listing.reset_version = listing.version + 1;
        } else if listing.loading {
            return;
        }
        listing.version += 1;
        listing.loading = true;
        listing.error = None;
        let version = listing.version;
        let start = listing.items.len();
        self.background(ctx, move || {
            let result = if let Some(personal) = personal {
                let items = personal.items(catalog.as_deref());
                Ok(Page {
                    total_record_count: Some(items.len()),
                    items,
                })
            } else if let Some(catalog) = catalog.as_ref().filter(|catalog| {
                server.is_none()
                    || matches!(&query, Query::Playlist(id) if id.contains(':'))
                    || (!refresh_playlist
                        && !matches!(&query, Query::Playlist(id) if catalog.playlist(id).is_none()))
            }) {
                Ok(catalog.view(query))
            } else if scoped {
                let catalog = catalog.as_ref().unwrap();
                let server = server.as_ref().unwrap();
                match query {
                    Query::Playlists => catalog.scoped_playlists(server),
                    Query::Playlist(id) => catalog
                        .scoped_playlist(server, id)
                        .map(Option::unwrap_or_default),
                    _ => unreachable!(),
                }
                .map(|items| Page {
                    total_record_count: Some(items.len()),
                    items,
                })
            } else {
                let server = server.as_ref().unwrap();
                let playlists = matches!(query, Query::Playlists | Query::Playlist(_));
                if playlists || matches!(query, Query::Albums(Some(_))) || all_tracks {
                    catalog::all(server, query, &AtomicBool::new(false), |_, _| {}).map(
                        |mut items| {
                            if playlists && let Some(catalog) = &catalog {
                                catalog.enrich_playlist(&mut items);
                            }
                            Page {
                                total_record_count: Some(items.len()),
                                items,
                            }
                        },
                    )
                } else {
                    server.page(query, start)
                }
            };
            let result = result
                .map(|mut page| {
                    if slot == Slot::Playlists
                        && refresh_playlist
                        && server.is_some()
                        && let Some(catalog) = &catalog
                    {
                        catalog.include_other_playlists(&mut page);
                    }
                    ListingPage::new(slot, page, quality)
                })
                .map_err(|err| err.to_string());
            Message::Page(slot, version, result)
        });
    }

    fn column_context(&self, slot: Slot) -> ColumnContext {
        match slot {
            Slot::PlaylistTracks => ColumnContext::Playlist,
            Slot::Tracks if self.album.is_some() => ColumnContext::Album,
            Slot::Tracks if self.artist.is_some() => ColumnContext::Artist,
            _ => ColumnContext::Library,
        }
    }

    fn playlist_filters_changed(&mut self) {
        self.selection.clear();
        self.forward.clear();
        self.listings[Slot::PlaylistTracks as usize].order = None;
    }

    fn interface_changed(&mut self, ctx: &Context) {
        let delay = Duration::from_millis(400);
        self.save_interface_at = Some(Instant::now() + delay);
        ctx.request_repaint_after(delay);
    }

    fn save_interface(&mut self) {
        if self.save_interface_at.take().is_some()
            && let Err(error) = Preferences::save_interface(&self.interface)
        {
            self.preferences_error = Some(msg!(
                "Impossible d’enregistrer l’affichage · {error}",
                [error]
            ));
        }
    }

    fn ordered_items(&mut self, slot: Slot) -> Option<Arc<[usize]>> {
        let order = self.interface.tables.get(self.column_context(slot)).order;
        let filters = (slot == Slot::PlaylistTracks && !self.playlist_filters.is_empty())
            .then_some(&self.playlist_filters);
        if order.is_original() && filters.is_none() {
            return None;
        }
        let listing = &mut self.listings[slot as usize];
        if let Some((cached, indices)) = &listing.order
            && *cached == order
        {
            return Some(indices.clone());
        }
        let search = filters.map_or_else(String::new, |filters| filters.search.to_lowercase());
        let indices: Arc<[usize]> = order
            .items(&listing.items, |item| {
                filters.is_none_or(|filters| filters.matches(item, &search))
            })
            .into();
        listing.order = Some((order, indices.clone()));
        Some(indices)
    }

    fn ordered_artist_albums(&mut self, order: ArtistAlbumOrder) -> Arc<[usize]> {
        let listing = &mut self.listings[Slot::Albums as usize];
        if let Some((cached, indices)) = &listing.album_order
            && *cached == order
        {
            return indices.clone();
        }
        let indices: Arc<[usize]> = order.items(&listing.items).into();
        listing.album_order = Some((order, indices.clone()));
        indices
    }

    fn active_item(&mut self, slot: Slot) -> Option<usize> {
        let listing = &mut self.listings[slot as usize];
        if let Some((version, index)) = listing.active
            && version == self.detail_version
        {
            return index;
        }
        let index = self
            .current
            .as_ref()
            .and_then(|track| track.position_in(&listing.items));
        listing.active = Some((self.detail_version, index));
        index
    }

    fn choose_playlist(&mut self, item: Item, play: bool, ctx: &Context) {
        if play {
            self.pending_playlist = Some(item.id.clone());
        }
        let same = self
            .playlist
            .as_ref()
            .is_some_and(|prior| prior.id == item.id);
        if same && play && !self.listing(Slot::PlaylistTracks).loading {
            self.pending_playlist = None;
            self.play_playlist(ctx);
        } else if !same {
            self.listening.close_editor();
            if !play {
                self.pending_playlist = None;
            }
            self.selection.clear();
            self.playlist_filters = PlaylistFilters::default();
            self.playlist_search_input.clear();
            self.playlist = Some(item);
            self.load(Slot::PlaylistTracks, true, ctx);
        }
    }

    fn request_grid_cover(&mut self, key: CoverKey, ctx: &Context) {
        if self.grid_covers.contains_key(&key)
            || self.grid_pending.len() >= 8
            || !self.grid_pending.insert(key.clone())
        {
            return;
        }
        let version = self.grid_cover_version;
        if key.id.starts_with("art-") && key.tag == "full" {
            let cache = self.sources.cache.clone();
            self.background(ctx, move || {
                let image = cache
                    .and_then(|c| c.cover(&key).ok().flatten())
                    .and_then(|data| library::image(&data));
                Message::GridCover(version, key, image)
            });
            return;
        }
        let cache = self.cache.clone();
        let server = self.server.clone();
        let fallback = self
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.cover_fallback(&key));
        self.background(ctx, move || {
            let image =
                library::get_cover(cache.as_ref(), server.as_ref(), &key, fallback.as_ref());
            Message::GridCover(version, key, image)
        });
    }

    fn refresh_catalog_views(&mut self, ctx: &Context) {
        for slot in [
            Slot::Artists,
            Slot::Albums,
            Slot::Tracks,
            Slot::Playlists,
            Slot::PlaylistTracks,
        ] {
            self.load(slot, true, ctx);
        }
    }

    fn install_catalog(&mut self, catalog: Arc<Catalog>, ctx: &Context) {
        self.grid_covers.retain(|_, cover| cover.is_some());
        if self.active_folders().is_some() {
            let ids = catalog.track_ids();
            self.keep_synced_tracks(&ids);
        }
        self.sources
            .install_library(self.emby_account.as_deref(), catalog.clone());
        self.catalog = Some(catalog);
        self.sources.dirty = true;
        self.refresh_library(ctx);
    }

    fn keep_synced_tracks(&mut self, ids: &HashSet<&str>) {
        let allowed = |track: &Track| match &track.source {
            TrackSource::Emby(id) => ids.contains(id.as_str()),
            TrackSource::File(_) | TrackSource::Remote(..) => true,
        };
        let queued = self.queue.len();
        self.queue.retain(allowed);
        if queued != self.queue.len() {
            self.clear_queue_selection();
        }
        self.history.retain(allowed);
        self.forward.retain(allowed);
        self.program.retain(allowed);
    }

    fn start_sync(&mut self, ctx: &Context) {
        if self.sync_cancel.is_some() {
            return;
        }
        let Some(server) = self.server.clone() else {
            return;
        };
        let cache = self.cache.clone();
        let folders = self.active_folders().cloned();
        let needs_catalog = self.catalog.is_none();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.sync_cancel = Some(cancelled.clone());
        self.sync_version += 1;
        let version = self.sync_version;
        self.next_sync = None;
        self.sync_note = Some(tr("Synchronisation Emby en cours…").into());
        let send = self.send.clone();
        let progress_ctx = ctx.clone();
        self.background(ctx, move || {
            let publish = |message| {
                let _ = send.send(message);
                progress_ctx.request_repaint();
            };
            let result = (|| -> Result<()> {
                let catalog = Arc::new(Catalog::fetch(
                    &server,
                    folders.as_ref(),
                    &cancelled,
                    |note| {
                        publish(Message::SyncProgress(version, note));
                    },
                )?);
                if cancelled.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let Some(cache) = cache else {
                    publish(Message::Catalog(version, catalog));
                    return Err(tr("Cache indisponible.").into());
                };
                let saved = cache.save(&catalog);
                if needs_catalog || !matches!(saved, Ok(false)) {
                    publish(Message::Catalog(version, catalog.clone()));
                }
                saved?;
                cache.sync_covers(&catalog, &server, &cancelled, |done, total| {
                    publish(Message::SyncProgress(
                        version,
                        msg!("Pochettes Emby · {done}/{total}", [done, total]),
                    ));
                })
            })();
            Message::SyncFinished(version, result.map_err(SyncFailure::new))
        });
    }

    fn save_preferences(&mut self) -> bool {
        let preferences = Preferences {
            sources: self.sources.configs.clone(),
            catalog_id: self.catalog_id.clone(),
            address: String::new(),
            token: String::new(),
            user: String::new(),
            emby_folders: self.emby_folders.clone(),
            audio: self.settings.clone(),
            mcp: self.mcp_settings.clone(),
            playback_modes: self.playback_modes,
            interface: self.interface.clone(),
        };
        self.preferences_error = preferences
            .save()
            .err()
            .map(|err| msg!("Impossible d’enregistrer les réglages · {err}", [err]));
        self.preferences_error.is_none()
    }

    fn active_folders(&self) -> Option<&Folders> {
        self.emby_folders.get(self.emby_account.as_ref()?)
    }

    fn editing_connected_account(&self) -> bool {
        !self.connecting
            && self.server.is_some()
            && self
                .sources
                .library_config(self.emby_account.as_deref())
                .is_some()
    }

    fn browse_folders(&mut self, ctx: &Context) {
        let Some(server) = self.server.clone() else {
            return;
        };
        let parent = self
            .folder_picker
            .path
            .last()
            .map(|folder| folder.id.clone());
        self.folder_picker.contents = None;
        self.folder_picker.version += 1;
        let version = self.folder_picker.version;
        self.background(ctx, move || {
            Message::Folders(
                version,
                server
                    .folders(parent.as_deref())
                    .map_err(|err| err.to_string()),
            )
        });
    }

    fn open_settings(&mut self, ctx: &Context) {
        self.sources.begin_edit();
        self.draft_language = self.interface.language;
        self.draft_audio = self.settings.clone();
        self.draft_karaoke = self.interface.karaoke;
        self.folder_picker.draft = self.active_folders().cloned();
        self.settings_open = true;
        #[cfg(windows)]
        self.refresh_outputs(ctx);
        let artwork = self.system_palettes.artwork;
        self.system_palettes = SystemPalettes::load();
        self.system_palettes.artwork = artwork;
        self.preview_theme(self.interface.theme, ctx);
        if self.server.is_some() && !self.connecting {
            self.folder_picker.path.clear();
            self.browse_folders(ctx);
        }
    }

    fn artwork_theme(&mut self, ctx: &Context, image: Option<&egui::ColorImage>) {
        self.system_palettes.artwork = image
            .map(appearance::artwork_palette)
            .unwrap_or(appearance::Palette::RUMBY);
        if self.draft_theme == Theme::Artwork {
            self.preview_theme(Theme::Artwork, ctx)
        }
    }

    fn preview_theme(&mut self, theme: Theme, ctx: &Context) {
        self.draft_theme = theme;
        appearance::apply(ctx, theme.palette(&self.system_palettes));
    }

    fn close_settings(&mut self, ctx: &Context) {
        self.settings_open = false;
        self.interface.language.activate();
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        self.preview_theme(self.interface.theme, ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn save_settings(&mut self, ctx: &Context) -> bool {
        if let Err(e) = self.sources.validate() {
            self.preferences_error = Some(e.to_string());
            return false;
        }
        let old_sources = std::mem::replace(&mut self.sources.configs, self.sources.draft.clone());
        let previous_karaoke = std::mem::replace(&mut self.interface.karaoke, self.draft_karaoke);
        let previous_language =
            std::mem::replace(&mut self.interface.language, self.draft_language);
        let previous_theme = std::mem::replace(&mut self.interface.theme, self.draft_theme);
        let previous = std::mem::replace(&mut self.settings, self.draft_audio.clone());
        let before_folders = self.emby_folders.clone();
        if self.editing_connected_account()
            && let Some(account) = &self.emby_account
        {
            if let Some(draft) = &self.folder_picker.draft {
                self.emby_folders.insert(account.clone(), draft.clone());
            } else {
                self.emby_folders.remove(account);
            }
        }
        if !self.save_preferences() {
            self.sources.configs = old_sources;
            self.settings = previous;
            self.emby_folders = before_folders;
            self.interface.language = previous_language;
            self.interface.theme = previous_theme;
            self.interface.karaoke = previous_karaoke;
            return false;
        }
        if self.sources.configs != old_sources {
            self.refresh_sources(ctx);
        }
        if self.emby_folders != before_folders {
            self.switch_folders(ctx);
        }
        if previous != self.settings && self.playback.running() {
            self.restart(self.playback.position());
        }
        true
    }

    fn clear_catalog(&mut self) {
        if let Some(cancelled) = self.sync_cancel.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
        self.sync_version += 1;
        self.next_sync = None;
        self.catalog = None;
        self.sources.library = None;
        self.sources.dirty = true;
        self.shuffle = Shuffle::default();
        self.playlist_edits.clear();
        self.genres.clear();
        self.years.clear();
        self.genre = None;
        self.year = None;
        self.quality = None;
        self.grid_cover_version += 1;
        self.pending_grid_item = None;
        self.album_selection.clear();
        self.grid_covers.clear();
        self.grid_pending.clear();
        self.grid_order.clear();
        self.selection_cover_version += 1;
        self.selection_key = None;
        self.selection_cover = None;
        self.selection_info = None;
        self.selection_error = None;
        self.artist = None;
        self.album = None;
        self.playlist = None;
        self.pending_playlist = None;
        self.playlist_filters = PlaylistFilters::default();
        self.playlist_search_input.clear();
        self.selection.clear();
        for listing in &mut self.listings {
            *listing = Listing {
                version: listing.version + 1,
                ..Default::default()
            };
        }
    }

    fn switch_folders(&mut self, ctx: &Context) {
        self.clear_catalog();
        self.cache = self
            .cache
            .take()
            .map(|cache| cache.with_folders(self.active_folders()));
        let Some(cache) = self.cache.clone() else {
            return;
        };
        self.sync_note = Some(tr("Chargement des dossiers synchronisés…").into());
        self.background(ctx, move || {
            let result = cache.load().map_err(|err| err.to_string());
            Message::Cached(cache, result)
        });
    }

    fn remove_emby_from_pending(&mut self) {
        let local = |track: &Track| !matches!(track.source, TrackSource::Emby(_));
        self.queue.retain(local);
        self.history.retain(local);
        self.forward.retain(local);
        self.program.retain(local);
    }

    fn set_mcp_enabled(&mut self, enabled: bool, ctx: &Context) {
        self.mcp_error = None;
        let mut settings = self.mcp_settings.clone();
        settings.enabled = enabled;
        let listener = if enabled && self.mcp_listener.is_none() {
            match mcp::Listener::start(self.send.clone(), ctx.clone()) {
                Ok(listener) => Some(listener),
                Err(error) => {
                    self.mcp_error = Some(msg!(
                        "Impossible de lancer le serveur MCP · {error}",
                        [error]
                    ));
                    return;
                }
            }
        } else {
            None
        };
        if settings.enabled != self.mcp_settings.enabled {
            let previous = std::mem::replace(&mut self.mcp_settings, settings);
            if !self.save_preferences() {
                self.mcp_settings = previous;
                return;
            }
        }
        if let Some(listener) = listener {
            self.mcp_listener = Some(listener);
        } else if !enabled {
            self.mcp_listener = None;
        }
    }

    fn export_mcp(&mut self, kind: mcp_export::Kind, ctx: &Context) {
        if matches!(self.mcp_export, mcp_export::Status::Choosing) {
            return;
        }
        self.mcp_export = mcp_export::Status::Choosing;
        self.background(ctx, move || {
            Message::McpExport(kind.export().map_err(|error| error.to_string()))
        });
    }

    fn reconcile_library(&mut self, ctx: &Context) {
        if self
            .sources
            .library_config(self.emby_account.as_deref())
            .is_some()
        {
            return;
        }
        let only = {
            let mut servers = self.sources.emby_servers().map(|(_, server)| server);
            let first = servers.next();
            first.filter(|_| servers.next().is_none())
        };
        if let Some(server) = only {
            self.select_library(server, ctx);
        } else if self.emby_account.is_some() {
            self.disconnect_library();
        }
    }

    fn disconnect_library(&mut self) {
        self.sources.release_library(self.emby_account.as_deref());
        self.connection_version += 1;
        self.connecting = false;
        self.emby_account = None;
        self.server = None;
        self.cache = None;
        self.connection_error = None;
        self.sync_note = None;
        self.clear_catalog();
        self.folder_picker.draft = None;
        self.folder_picker.path.clear();
        self.folder_picker.contents = None;
        self.folder_picker.version += 1;
        self.playlist_dialog = None;
        self.playlist_busy = false;
        self.playlist_feedback = None;
        self.remove_emby_from_pending();
        if self
            .current
            .as_ref()
            .is_some_and(|track| matches!(track.source, TrackSource::Emby(_)))
        {
            self.playback.stop();
            self.current = None;
            self.analysis = waveform::TrackAnalysis::default();
            self.follow_playing = false;
            self.cover = None;
            self.playing_artwork = None;
            self.instrumental = instrumental::Mode::Original;
            self.detail_version += 1;
        }
    }

    fn connect(&mut self, ctx: &Context) {
        if let Some(server) = self
            .sources
            .library_config(self.emby_account.as_deref())
            .and_then(sources::Config::server)
        {
            self.select_library(server, ctx);
        }
    }

    fn select_library(&mut self, server: Server, ctx: &Context) {
        let account = server.account_key();
        if self.emby_account.as_ref() != Some(&account) {
            self.disconnect_library();
            self.emby_account = Some(account);
            self.folder_picker.draft = self.active_folders().cloned();
        } else if self.connecting {
            return;
        }
        self.connection_version += 1;
        let version = self.connection_version;
        self.connection_error = None;
        self.connecting = true;
        self.next_sync = None;
        let cache = match Cache::for_server(&server) {
            Ok(cache) => Some(cache.with_folders(self.active_folders())),
            Err(error) => {
                self.sync_note = Some(msg!("Cache local indisponible · {error}", [error]));
                None
            }
        };
        self.cache = cache.clone();
        let cache_to_load = cache.filter(|_| self.catalog.is_none());
        let send = self.send.clone();
        let loaded_ctx = ctx.clone();
        self.background(ctx, move || {
            if let Some(cache) = cache_to_load {
                let previous = cache.load().map_err(|err| err.to_string());
                let _ = send.send(Message::Cached(cache, previous));
                loaded_ctx.request_repaint();
            }
            Message::Connection(version, server.connect().map_err(SyncFailure::new))
        });
    }

    fn set_server(&mut self, connected: Server, ctx: &Context) {
        self.connection_error = None;
        self.server = Some(connected);
        self.selection_key = None;
        if self.settings_open {
            self.browse_folders(ctx);
        }
        if self.catalog.is_none() {
            self.refresh_catalog_views(ctx);
        }
        self.start_sync(ctx);
    }

    fn choose_files(&mut self, ctx: &Context) {
        if self.choosing_files {
            return;
        }
        self.choosing_files = true;
        self.background(ctx, || {
            Message::Files(dialogs::open_audio().map_err(|err| err.to_string()))
        });
    }

    fn open_files(&mut self, files: Vec<PathBuf>, ctx: &Context) {
        let tracks = files
            .into_iter()
            .filter(|path| path.is_file())
            .map(Track::local)
            .collect();
        self.play_program(tracks, None, ctx);
    }

    fn show_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            if tab == Tab::Queue {
                self.tab_behind_queue = self.tab;
            }
            if self.playback_modes.shuffle
                && tab != Tab::Queue
                && (self.tab != Tab::Queue || self.tab_behind_queue != tab)
            {
                self.forward.clear();
            }
            self.tab = tab;
            self.selection.clear();
            self.pending_grid_item = None;
        }
    }

    fn has_queued_tracks(&self) -> bool {
        !self.queue.is_empty()
            || self
                .startup_session
                .as_ref()
                .is_some_and(|session| !session.queue.is_empty())
    }

    fn clear_queue(&mut self) -> Result<()> {
        self.queue.clear();
        if let Some(session) = &mut self.startup_session {
            session.queue.clear();
        }
        self.clear_queue_selection();
        self.save_listening_session()
    }

    fn clear_queue_selection(&mut self) {
        if self.tab == Tab::Queue {
            self.selection.clear();
        }
    }

    fn show_library_view(&mut self, view: LibraryView, ctx: &Context) {
        if view != LibraryView::Tracks && (self.artist.is_some() || self.album.is_some()) {
            self.select_artist(None, ctx);
        }
        self.show_tab(Tab::Library);
        self.library_view = view;
        self.pending_grid_item = None;
    }

    fn select_artist(&mut self, artist: Option<Item>, ctx: &Context) {
        self.show_library_view(LibraryView::Tracks, ctx);
        self.artist = artist;
        self.album = None;
        self.artist_tracks = self.genre.is_some() || self.year.is_some() || self.quality.is_some();
        self.selection.clear();
        self.search.clear();
        self.search_input.clear();
        self.load(Slot::Albums, true, ctx);
        self.load(Slot::Tracks, true, ctx);
    }

    fn select_album(&mut self, album: Option<Item>, ctx: &Context) {
        self.show_library_view(LibraryView::Tracks, ctx);
        self.album = album;
        self.selection.clear();
        self.search.clear();
        self.search_input.clear();
        self.load(Slot::Tracks, true, ctx);
    }

    fn select_quality(&mut self, quality: Option<QualityFilter>, ctx: &Context) {
        self.quality = quality;
        self.show_library_view(LibraryView::Tracks, ctx);
        self.artist_tracks = true;
        self.selection.clear();
        self.load(Slot::Tracks, true, ctx);
    }

    fn track_artist(&self, track: &Track) -> Option<Item> {
        let id = track.artist_id.as_deref();
        let name = track.artist.split(", ").next().unwrap_or_default();
        self.library_catalog()
            .and_then(|catalog| catalog.artist(id, name))
            .or_else(|| {
                self.listing(Slot::Artists)
                    .items
                    .iter()
                    .find(|item| id.map_or_else(|| item.name == name, |id| item.id == id))
                    .cloned()
            })
            .or_else(|| {
                let id = id.filter(|_| self.active_folders().is_none());
                id.map(|id| Item {
                    id: id.into(),
                    name: name.into(),
                    ..Default::default()
                })
            })
    }

    fn track_album(&self, track: &Track) -> Option<Item> {
        let id = track.album_id.as_ref()?;
        self.library_catalog()
            .and_then(|catalog| catalog.album(id))
            .or_else(|| {
                self.listing(Slot::Albums)
                    .items
                    .iter()
                    .find(|item| &item.id == id)
                    .cloned()
            })
            .or_else(|| {
                self.active_folders().is_none().then(|| Item {
                    id: id.clone(),
                    name: track.album.clone(),
                    cached_cover: track.cover.clone(),
                    ..Default::default()
                })
            })
    }

    fn open_track_artist(&mut self, track: &Track, ctx: &Context) {
        if let Some(artist) = self.track_artist(track) {
            self.select_artist(Some(artist), ctx);
        }
    }

    fn open_track_album(&mut self, track: &Track, ctx: &Context) {
        if let Some(album) = self.track_album(track) {
            self.select_album(Some(album), ctx);
        }
    }

    fn playing_quality(&self, format: &playback::Technical) -> QualityFilter {
        let item = self.current_emby_id().and_then(|id| {
            self.catalog
                .as_ref()
                .and_then(|catalog| catalog.track(id))
                .or_else(|| {
                    [Slot::Tracks, Slot::PlaylistTracks]
                        .into_iter()
                        .flat_map(|slot| &self.listing(slot).items)
                        .find(|item| item.id == id)
                })
        });
        item.map(QualityFilter::from_item).unwrap_or_else(|| {
            QualityFilter::from_metadata(
                &format.codec,
                if format.container == "-" {
                    ""
                } else {
                    &format.container
                },
                (format.bitrate > 0).then_some(format.bitrate),
                (format.bits > 0).then_some(u32::from(format.bits)),
                (format.rate > 0).then_some(format.rate),
            )
        })
    }

    fn update_selection(&mut self, ctx: &Context) {
        let item = match self.tab {
            Tab::Library => self.album.as_ref().or(self.artist.as_ref()),
            Tab::Playlists => self.playlist.as_ref(),
            Tab::Queue => None,
        };
        let key = item.filter(|item| !item.id.contains(':')).map(|item| {
            (
                item.id.clone(),
                item.cover().or_else(|| Some(CoverKey::new(&item.id, ""))),
            )
        });
        if key == self.selection_key {
            return;
        }
        self.selection_key = key.clone();
        self.selection_cover = None;
        self.selection_info = None;
        self.selection_error = None;
        self.selection_cover_version += 1;
        if let Some((id, cover)) = key {
            let version = self.selection_cover_version;
            let cache = self.cache.clone();
            let server = self.server.clone();
            let fallback = cover
                .as_ref()
                .and_then(|key| self.catalog.as_ref()?.cover_fallback(key));
            let cover_cache = cache.clone();
            let cover_server = server.clone();
            if let Some(cover) = cover {
                self.background(ctx, move || {
                    Message::SelectionCover(
                        version,
                        library::get_cover(
                            cover_cache.as_ref(),
                            cover_server.as_ref(),
                            &cover,
                            fallback.as_ref(),
                        ),
                    )
                });
            }
            if self.tab != Tab::Playlists {
                let send = self.send.clone();
                let view_context = ctx.clone();
                self.background(ctx, move || {
                    if let Some(snapshot) = cache
                        .as_ref()
                        .and_then(|cache| cache.detail(&id).ok().flatten())
                    {
                        let _ = send.send(Message::SelectionInfo(version, Ok(snapshot)));
                        view_context.request_repaint();
                    }
                    let detail = server
                        .as_ref()
                        .ok_or(tr("Fiche disponible après connexion à Emby.").to_string())
                        .and_then(|server| server.details(&id).map_err(|err| err.to_string()));
                    if let (Ok(detail), Some(cache)) = (&detail, &cache) {
                        let _ = cache.store_detail(&id, detail);
                    }
                    Message::SelectionInfo(version, detail)
                });
            }
        }
    }

    fn rebind_selection(&mut self) {
        if let Some(catalog) = self.library_catalog().cloned() {
            self.artist = self
                .artist
                .as_ref()
                .and_then(|item| catalog.artist(Some(&item.id), &item.name));
            self.album = self.album.as_ref().and_then(|item| catalog.album(&item.id));
            self.playlist = self.playlist.as_ref().and_then(|item| {
                if listening::personal(&item.id) {
                    return Some(item.clone());
                }
                catalog.playlist(&item.id).or_else(|| {
                    self.playlist_edits
                        .contains_key(&item.id)
                        .then(|| item.clone())
                })
            });
        }
    }

    fn listing_program(
        &mut self,
        slot: Slot,
        selected: Option<usize>,
    ) -> (Vec<Track>, Option<usize>) {
        let order = self.ordered_items(slot);
        let items = &self.listing(slot).items;
        let order = order.as_deref();
        let mut tracks = Vec::new();
        let mut selected_track = None;
        for row in 0..order.map_or(items.len(), <[usize]>::len) {
            let item = &items[order.map_or(row, |order| order[row])];
            if item.is_audio() {
                if selected == Some(row) {
                    selected_track = Some(tracks.len());
                }
                tracks.push(Track::from(item));
            }
        }
        (tracks, selected_track)
    }

    fn play_from_listing(&mut self, slot: Slot, row: usize, ctx: &Context) {
        if self.playback_modes.shuffle {
            let order = self.ordered_items(slot);
            let index = order
                .as_deref()
                .map_or(Some(row), |indices| indices.get(row).copied());
            if let Some(track) = index
                .and_then(|index| self.listing(slot).items.get(index))
                .filter(|item| item.is_audio())
                .map(Track::from)
            {
                self.program = Program::default();
                self.shuffle = Shuffle::default();
                self.play_direct(track, ctx);
            }
            return;
        }
        let (tracks, selected) = self.listing_program(slot, Some(row));
        self.play_program(tracks, selected, ctx);
    }

    fn play_playlist(&mut self, ctx: &Context) {
        if self.playback_modes.shuffle {
            self.shuffle = Shuffle::default();
            if let Some(track) = self.draw_visible_track(Slot::PlaylistTracks, None) {
                self.program = Program::default();
                self.play_direct(track, ctx);
            }
            return;
        }
        let (tracks, _) = self.listing_program(Slot::PlaylistTracks, None);
        self.play_program(tracks, None, ctx);
    }

    fn play_program(&mut self, tracks: Vec<Track>, selected: Option<usize>, ctx: &Context) {
        self.begin_program(tracks, selected, false, ctx);
    }

    fn begin_program(
        &mut self,
        tracks: Vec<Track>,
        selected: Option<usize>,
        mixed: bool,
        ctx: &Context,
    ) {
        if tracks.is_empty() {
            return;
        }
        let shuffle = self.playback_modes.shuffle;
        let first = selected.unwrap_or_else(|| {
            if shuffle {
                random_index(tracks.len())
            } else {
                0
            }
        });
        let track = tracks[first].clone();
        self.program = if mixed {
            Program::mixed(tracks, first, shuffle)
        } else if shuffle && matches!(track.source, TrackSource::Emby(_)) {
            Program::default()
        } else {
            Program::new(tracks, Some(first), shuffle)
        };
        self.shuffle = Shuffle::default();
        self.play_direct(track, ctx);
    }

    fn play_direct(&mut self, track: Track, ctx: &Context) {
        self.forward.clear();
        self.play(track, ctx);
    }

    fn main_slot(&self) -> Slot {
        let tab = if self.tab == Tab::Queue {
            self.tab_behind_queue
        } else {
            self.tab
        };
        if tab == Tab::Playlists && self.playlist.is_some() {
            Slot::PlaylistTracks
        } else {
            Slot::Tracks
        }
    }

    fn shuffles_visible_tracks(&self) -> bool {
        self.playback_modes.shuffle
            && (self.program.is_empty()
                || (!self.program.mixed && !self.program.independent_of_emby()))
    }

    fn shuffle_selection(&self, slot: Slot) -> ShuffleSelection {
        ShuffleSelection {
            query: self.listing_query(slot).unwrap(),
            filters: (slot == Slot::PlaylistTracks).then(|| self.playlist_filters.clone()),
        }
    }

    fn draw_visible_track(&mut self, slot: Slot, current: Option<&str>) -> Option<Track> {
        let selection = self.shuffle_selection(slot);
        self.shuffle
            .choose(
                selection,
                &self.listings[slot as usize].items,
                current,
                self.playback_modes.repeat,
            )
            .map(Track::from)
    }

    fn waiting_for_visible_tracks(&self) -> bool {
        let listing = self.listing(self.main_slot());
        self.awaiting_scoped_catalog() || (listing.loading && listing.items.is_empty())
    }

    fn current_emby_id(&self) -> Option<&str> {
        match &self.current.as_ref()?.source {
            TrackSource::Emby(id) => Some(id),
            TrackSource::File(_) | TrackSource::Remote(..) => None,
        }
    }

    fn awaiting_scoped_catalog(&self) -> bool {
        self.active_folders().is_some() && self.catalog.is_none()
    }

    fn can_use_program(&self) -> bool {
        !self.awaiting_scoped_catalog()
            || self
                .forward
                .last()
                .or_else(|| self.queue.front())
                .map_or_else(
                    || self.program.independent_of_emby(),
                    |track| !matches!(track.source, TrackSource::Emby(_)),
                )
    }

    fn can_go_next(&self) -> bool {
        if !self.can_use_program() {
            return false;
        }
        if !self.queue.is_empty() || !self.forward.is_empty() {
            return true;
        }
        let slot = self.main_slot();
        let items = &self.listing(slot).items;
        if self.shuffles_visible_tracks() {
            return self.waiting_for_visible_tracks()
                || self.shuffle.can_advance(
                    &self.shuffle_selection(slot),
                    items,
                    self.current_emby_id(),
                    self.playback_modes.repeat,
                );
        }
        self.program.can_advance(self.playback_modes.repeat)
            || (self.program.is_empty() && items.iter().any(Item::is_audio))
    }

    fn set_shuffle(&mut self, shuffle: bool) {
        self.set_playback_modes(PlaybackModes {
            shuffle,
            ..self.playback_modes
        });
    }

    fn set_repeat(&mut self, repeat: RepeatMode) {
        self.set_playback_modes(PlaybackModes {
            repeat,
            ..self.playback_modes
        });
    }

    fn set_playback_modes(&mut self, modes: PlaybackModes) {
        if self.playback_modes == modes {
            return;
        }
        if self.playback_modes.shuffle != modes.shuffle {
            self.shuffle = Shuffle::default();
            if !modes.shuffle && self.shuffles_visible_tracks() {
                self.program = Program::default();
            }
        }
        self.playback_modes = modes;
        if let Err(error) = Preferences::save_playback_modes(modes) {
            let message = msg!(
                "Impossible d’enregistrer les modes de lecture · {error}",
                [error]
            );
            self.preferences_error = Some(message.clone());
            self.error = Some(message);
        }
    }

    fn start_automatically(&mut self, ctx: &Context) {
        let Some(pending) = &self.startup_session else {
            return;
        };
        if self.awaiting_scoped_catalog()
            || (pending.current.is_none()
                && pending.queue.is_empty()
                && pending.program.is_empty()
                && self.catalog.is_none()
                && self.sync_cancel.is_some())
            || (self.server.is_none()
                && self.emby_account.is_some()
                && (self.connecting && pending.emby_account.is_some()
                    || pending
                        .current
                        .as_ref()
                        .is_some_and(|track| matches!(track.source, TrackSource::Emby(_)))))
        {
            return;
        }
        let mut session = self.startup_session.take().unwrap();
        session.keep_available(self.server.as_ref());
        session.retain_tracks(|track| self.sources.available(track));
        if let Some(catalog) = self
            .catalog
            .as_ref()
            .filter(|_| self.active_folders().is_some())
        {
            let ids = catalog.track_ids();
            session.retain_tracks(|track| match &track.source {
                TrackSource::Emby(id) => ids.contains(id.as_str()),
                TrackSource::File(_) | TrackSource::Remote(..) => true,
            });
        }
        if !session.queue.is_empty() {
            self.clear_queue_selection();
        }
        session.queue.append(&mut self.queue);
        self.queue = std::mem::take(&mut session.queue);
        self.history = std::mem::take(&mut session.history);
        self.program = std::mem::take(&mut session.program);
        if let Some(track) = session.current.take() {
            let position = session.resume_position(&track);
            self.set_track(track, position, ctx);
        } else {
            if !self.queue.is_empty() || !self.program.is_empty() {
                self.next(ctx);
            }
        }
    }

    fn save_listening_session(&self) -> Result<()> {
        if let Some(pending) = &self.startup_session {
            let mut session = pending.clone();
            session.queue.extend(self.queue.iter().cloned());
            return session.save();
        }
        let mut current = self.current.clone();
        if let Some(track) = &mut current {
            track.duration = self.playback.duration;
        }
        let mut session = ListeningSession::new(
            self.server.as_ref().map(Server::account_key),
            current,
            self.queue.clone(),
            self.program.clone(),
            self.history.clone(),
            self.playback.position(),
        );
        session.library_source = self
            .sources
            .library_config(self.emby_account.as_deref())
            .map(sources::Config::key);
        session.save()
    }

    fn play(&mut self, track: Track, ctx: &Context) {
        if let Some(previous) = self.current.take() {
            self.history.push(previous);
        }
        self.set_track(track, 0.0, ctx);
    }

    fn set_track(&mut self, track: Track, position: f64, ctx: &Context) {
        self.startup_session = None;
        self.waiting_for_shuffle = false;
        self.instrumental = instrumental::Mode::Original;
        self.detail_version += 1;
        self.follow_playing = true;
        self.cover = None;
        self.playing_artwork = None;
        self.requested_playing_cover = false;
        self.lyric_line = None;
        self.pending_seek = None;
        self.playback.duration = track.duration;
        let catalog_item = match &track.source {
            TrackSource::Emby(id) => self.catalog.as_ref().and_then(|c| c.track(id)),
            TrackSource::File(_) | TrackSource::Remote(..) => None,
        };
        self.karaoke.music = library::MusicTags {
            genre: catalog_item
                .and_then(|item| item.genres.as_ref())
                .map(|genres| genres.join("/"))
                .unwrap_or_default(),
            year: catalog_item.and_then(Item::year),
            bpm: None,
        };
        self.current = Some(track.clone());
        self.restart(position);
        self.analysis.select(&track.source, ctx);
        let server = self.server.clone();
        let cache = if !matches!(track.source, TrackSource::Emby(_)) {
            self.sources.cache.clone()
        } else {
            self.cache.clone()
        };
        let fallback = track
            .cover
            .as_ref()
            .and_then(|key| self.catalog.as_ref()?.cover_fallback(key));
        let version = self.detail_version;
        self.background(ctx, move || {
            Message::Details(
                version,
                Details::load(&track, server.as_ref(), cache.as_ref(), fallback.as_ref()),
            )
        });
    }

    fn restart(&mut self, position: f64) {
        self.waiting_for_shuffle = false;
        self.error = None;
        if let Some(track) = &self.current {
            let position = if self.playback.duration > 0.0 {
                position.min((self.playback.duration - 0.05).max(0.0))
            } else {
                position
            };
            let mut processed;
            let track = if let instrumental::Mode::Ready(path) = &self.instrumental {
                processed = track.clone();
                processed.source = TrackSource::File(path.clone());
                &processed
            } else {
                track
            };
            if let Err(err) = self.playback.start(
                track,
                self.server.as_ref(),
                &self.settings,
                position,
                &self.send,
            ) {
                self.playback.stop();
                self.error = Some(err.to_string());
            }
        }
    }

    fn stop_playback(&mut self) {
        self.startup_session = None;
        self.waiting_for_shuffle = false;
        self.playback.stop();
        self.error = None;
        self.pending_seek = None;
    }

    fn toggle_playback(&mut self, ctx: &Context) {
        self.waiting_for_shuffle = false;
        if self.playback.running() {
            self.playback.pause_at(self.playback.position());
        } else if self.current.is_some() {
            let position = if self.playback.paused {
                self.playback.position()
            } else {
                0.0
            };
            self.restart(position);
        } else {
            self.next(ctx);
        }
    }

    fn next(&mut self, ctx: &Context) {
        self.waiting_for_shuffle = false;
        if !self.can_use_program() {
            self.waiting_for_shuffle =
                self.shuffles_visible_tracks() && self.waiting_for_visible_tracks();
            return;
        }
        let track = self
            .forward
            .pop()
            .or_else(|| {
                let track = self.queue.pop_front();
                if track.is_some() && self.tab == Tab::Queue {
                    self.selection.pop_front();
                }
                track
            })
            .or_else(|| {
                if self.shuffles_visible_tracks() {
                    if self.waiting_for_visible_tracks() {
                        self.waiting_for_shuffle = true;
                        return None;
                    }
                    let slot = self.main_slot();
                    let current = self.current_emby_id().map(str::to_owned);
                    self.draw_visible_track(slot, current.as_deref())
                } else {
                    if self.program.is_empty() {
                        let (tracks, _) = self.listing_program(self.main_slot(), None);
                        let selected = self.current.as_ref().and_then(|current| {
                            tracks.iter().position(|track| {
                                track.source == current.source
                                    && track.playlist_item_id == current.playlist_item_id
                            })
                        });
                        self.program = Program::new(tracks, selected, false);
                    }
                    self.program
                        .next(self.playback_modes.shuffle, self.playback_modes.repeat)
                }
            });
        if let Some(track) = track {
            self.play(track, ctx);
        }
    }

    fn finish_track(&mut self, ctx: &Context) {
        if self.playback_modes.repeat == RepeatMode::One && self.current.is_some() {
            self.restart(0.0);
        } else {
            self.next(ctx);
        }
    }

    fn previous(&mut self, ctx: &Context) {
        if self.playback.position() > 3.0 {
            self.restart(0.0);
        } else {
            self.previous_track(ctx);
        }
    }

    fn previous_track(&mut self, ctx: &Context) {
        if !self.awaiting_scoped_catalog()
            && let Some(track) = self.history.pop()
        {
            if let Some(current) = self.current.take() {
                self.forward.push(current);
            }
            self.set_track(track, 0.0, ctx);
        }
    }

    fn seek(&mut self, position: f64) {
        if self.playback.running() {
            self.restart(position);
        } else {
            self.playback.pause_at(position);
        }
    }
}

fn khz(rate: u32) -> String {
    let text = format!("{} kHz", f64::from(rate) / 1000.);
    if i18n::Language::current() == i18n::Language::En {
        text
    } else {
        text.replace('.', ",")
    }
}

fn random_index(length: usize) -> usize {
    let mut bytes = [0; 8];
    let _ = getrandom::fill(&mut bytes);
    (u64::from_ne_bytes(bytes) % length as u64) as usize
}

impl Desktop {
    fn handle_message(&mut self, message: Message, ctx: &Context) {
        match message {
            Message::LocalIndexed(key, job, rows) => self.local_indexed(&key, &job, rows),
            Message::Local(key, job, result) => self.finish_local(key, job, result, ctx),
            Message::ServerPlaylists(version, key, playlists) => {
                self.sources.playlists(version, &key, playlists)
            }
            Message::SourceCached(version, key, rows) => self.sources.cached(version, &key, rows),
            Message::Source(version, key, result) => {
                if !self
                    .sources
                    .library_config(self.emby_account.as_deref())
                    .is_some_and(|c| c.key() == key)
                {
                    self.sources.received_remote(version, key, result);
                }
            }
            Message::PlaybackChanged | Message::Shutdown => {}
            #[cfg(not(target_os = "macos"))]
            Message::MediaKey(action) => self.handle_media_key(action, ctx),
            Message::Mcp(call) => self.handle_mcp(call, ctx),
            Message::McpCompleted(completed) => self.finish_mcp(*completed, ctx),
            Message::PlaylistEdited(completed) => self.finish_playlist_edit(completed, ctx),
            Message::PlaylistFile(account, result) => {
                if account == self.emby_account {
                    self.finish_playlist_file(result, ctx);
                }
            }
            Message::McpExport(result) => {
                self.mcp_export = match result {
                    Ok(Some(path)) => mcp_export::Status::Saved(path),
                    Ok(None) => mcp_export::Status::Idle,
                    Err(error) => mcp_export::Status::Failed(error),
                };
            }
            Message::Connection(version, result) => {
                if version != self.connection_version {
                    return;
                }
                self.connecting = false;
                match result {
                    Ok(server) => self.set_server(server, ctx),
                    Err(failure) => {
                        self.next_sync = failure.retry_at;
                        let error = failure.message;
                        self.sources
                            .library_error(self.emby_account.as_deref(), error.clone());
                        self.connection_error = Some(error);
                    }
                }
            }
            Message::Folders(version, result) => {
                if self.folder_picker.version == version {
                    self.folder_picker.contents = Some(result);
                }
            }
            Message::Cached(cache, result) if self.cache.as_ref() == Some(&cache) => {
                match result {
                    Ok(Some(catalog)) if self.catalog.is_none() => {
                        self.install_catalog(Arc::new(catalog), ctx);
                    }
                    Ok(_) => {}
                    Err(error) => self.sync_note = Some(msg!("Cache local · {error}", [error])),
                }
                if self.next_sync.is_none() {
                    self.start_sync(ctx);
                }
            }
            Message::Cached(..) => {}
            Message::Catalog(version, catalog) if version == self.sync_version => {
                self.playlist_edits.retain(|_, edited| *edited >= version);
                self.install_catalog(catalog, ctx);
            }
            Message::SyncProgress(version, note) if version == self.sync_version => {
                self.sync_note = Some(note);
            }
            Message::SyncFinished(version, result) if version == self.sync_version => {
                self.sync_cancel = None;
                self.next_sync = Some(Instant::now() + SYNC_INTERVAL);
                self.sync_note = Some(match result {
                    Ok(()) => {
                        self.sources
                            .clear_library_error(self.emby_account.as_deref());
                        tr("Bibliothèque synchronisée").to_string()
                    }
                    Err(failure) => {
                        if let Some(retry) = failure.retry_at {
                            self.next_sync = Some(retry);
                        }
                        let error = failure.message;
                        self.sources
                            .library_error(self.emby_account.as_deref(), error.clone());
                        eprintln!("Synchronisation Emby · {error}");
                        msg!("Synchronisation Emby · {error}", [error])
                    }
                });
            }
            Message::Catalog(..) | Message::SyncProgress(..) | Message::SyncFinished(..) => {}
            Message::Page(slot, version, page) => {
                let listing = &mut self.listings[slot as usize];
                if listing.version != version {
                    return;
                }
                listing.loading = false;
                match page {
                    Ok(ListingPage { page, qualities }) => {
                        let count = page.items.len();
                        listing.items.extend(page.items);
                        listing.qualities.extend(qualities);
                        listing.qualities.sort_unstable();
                        listing.qualities.dedup();
                        listing.album_order = None;
                        if slot == Slot::Playlists
                            && let Some(active) = &mut self.playlist
                            && let Some(updated) = listing
                                .items
                                .iter()
                                .find(|playlist| playlist.id == active.id)
                        {
                            *active = updated.clone();
                        }
                        if slot == Slot::PlaylistTracks {
                            listing.facets = PlaylistFacets::from_items(&listing.items);
                        }
                        listing.order = None;
                        listing.active = None;
                        // Playlists are fetched in full. Include the pinned entries already shown.
                        listing.total = if slot == Slot::Playlists {
                            Some(listing.items.len())
                        } else {
                            page.total_record_count
                        };
                        listing.more = count > 0
                            && listing
                                .total
                                .map_or(count == PAGE_SIZE, |total| listing.items.len() < total);
                    }
                    Err(error) => listing.error = Some(error),
                }
                if matches!(slot, Slot::PlaylistTracks)
                    && self.pending_playlist.as_ref().is_some_and(|id| {
                        self.playlist
                            .as_ref()
                            .is_some_and(|playlist| &playlist.id == id)
                    })
                {
                    self.pending_playlist = None;
                    self.play_playlist(ctx);
                }
            }
            Message::Instrumental(job, result) => {
                if let instrumental::Mode::Preparing(active) = &self.instrumental
                    && job.ptr_eq(&std::sync::Arc::downgrade(active))
                {
                    match result {
                        Ok(path) => {
                            self.instrumental = instrumental::Mode::Ready(path);
                            if self.playback.running() {
                                self.restart(self.playback.position());
                            }
                        }
                        Err(error) => {
                            self.instrumental = instrumental::Mode::Original;
                            self.error = Some(format!("Instrumental — {error}"));
                        }
                    }
                }
            }
            Message::Details(version, details) if version == self.detail_version => {
                self.artwork_theme(ctx, details.cover.as_ref());
                self.cover = details
                    .cover
                    .map(|cover| ctx.load_texture("Pochette", cover, TextureOptions::LINEAR));
                self.playing_artwork = details.artwork;
                let music = &mut self.karaoke.music;
                if music.genre.is_empty() {
                    music.genre = details.music.genre;
                }
                music.year = music.year.or(details.music.year);
                music.bpm = details.music.bpm;
                self.analysis.set_local_lyrics(details.lyrics);
            }
            Message::Details(..) => {}
            Message::LargeCover(version, image) => self.finish_artwork(version, image, ctx),
            Message::PlayingCover(version, image) if version == self.detail_version => {
                if let Some(image) = image
                    && self.cover.as_ref().is_none_or(|cover| {
                        image.size[0].max(image.size[1]) > cover.size()[0].max(cover.size()[1])
                    })
                {
                    self.artwork_theme(ctx, Some(&image));
                    self.cover = Some(ctx.load_texture(
                        "Pochette en haute définition",
                        image,
                        TextureOptions::LINEAR,
                    ));
                }
            }
            Message::PlayingCover(..) => {}
            Message::SelectionCover(version, image) if version == self.selection_cover_version => {
                self.selection_cover = image.map(|cover| {
                    ctx.load_texture("Pochette de la sélection", cover, TextureOptions::LINEAR)
                });
            }
            Message::SelectionCover(..) => {}
            Message::GridCover(version, key, image) => {
                if version == self.grid_cover_version {
                    self.grid_pending.remove(&key);
                    if self.grid_order.len() >= 160
                        && let Some(previous) = self.grid_order.pop_front()
                    {
                        self.grid_covers.remove(&previous);
                    }
                    self.grid_order.push_back(key.clone());
                    self.grid_covers.insert(
                        key,
                        image.map(|image| {
                            ctx.load_texture(
                                "Image de la bibliothèque",
                                image,
                                TextureOptions::LINEAR,
                            )
                        }),
                    );
                }
            }

            Message::SelectionInfo(version, info) if version == self.selection_cover_version => {
                match info {
                    Ok(info) => {
                        self.selection_info = Some(info);
                        self.selection_error = None;
                    }
                    Err(error) => self.selection_error = Some(error),
                }
            }
            Message::SelectionInfo(..) => {}
            #[cfg(not(windows))]
            Message::Outputs(Ok(outputs)) => {
                self.outputs = outputs;
                self.output_error = None;
            }
            #[cfg(not(windows))]
            Message::Outputs(Err(error)) => self.output_error = Some(error),
            #[cfg(windows)]
            Message::WindowsOutputs(backend, result) => {
                let current = if self.settings_open {
                    self.draft_audio.backend
                } else {
                    self.settings.backend
                };
                if backend == current {
                    match result {
                        Ok(outputs) => {
                            self.outputs = outputs;
                            self.output_error = None;
                        }
                        Err(error) => {
                            self.outputs.clear();
                            self.output_error = Some(error);
                        }
                    }
                }
            }
            Message::Files(files) => {
                self.choosing_files = false;
                match files {
                    Ok(files) => self.open_files(files, ctx),
                    Err(error) => self.error = Some(error),
                }
            }
        }
    }

    fn update_background(&mut self, ctx: &Context) {
        self.advance_sources(ctx);
        if self.next_sync.is_some_and(|next| Instant::now() >= next) {
            if self.sync_busy() {
                self.next_sync = Some(Instant::now() + Duration::from_secs(5));
            } else {
                self.next_sync = None;
                if self.server.is_some() {
                    self.start_sync(ctx);
                } else {
                    self.connect(ctx);
                }
            }
        }
        if self.waiting_for_shuffle
            && (!self.shuffles_visible_tracks() || !self.waiting_for_visible_tracks())
        {
            self.next(ctx);
            if !self.playback.running() && !self.waiting_for_shuffle {
                self.playback.release_clock();
            }
        }
        if let Some(result) = self.playback.poll() {
            match result {
                Ok(()) => {
                    self.finish_track(ctx);
                    self.playback.discard_unclaimed_join();
                    if !self.playback.running()
                        && (!self.waiting_for_shuffle || self.awaiting_scoped_catalog())
                    {
                        self.playback.release_clock();
                    }
                }
                Err(err) => {
                    self.playback.stop();
                    self.waiting_for_shuffle = false;
                    self.error = Some(err.to_string());
                }
            }
        }
        if self.playback.playing() {
            self.analysis.playback_started(self.server.as_ref(), ctx);
        }
        self.record_listening();
        if self.settings.gapless
            && self.playback.running()
            && self.playback.duration > 0.
            && self.playback.duration - self.playback.position() <= 12.
        {
            let next = if self.playback_modes.repeat == RepeatMode::One {
                self.current.as_ref()
            } else if self.can_use_program() {
                self.forward
                    .last()
                    .or_else(|| self.queue.front())
                    .or_else(|| {
                        if self.playback_modes.shuffle {
                            None
                        } else {
                            self.program.upcoming(self.playback_modes.repeat)
                        }
                    })
            } else {
                None
            };
            self.playback.preload(
                next.filter(|t| !matches!(t.source, TrackSource::Remote(..)) || t.duration > 0.),
            );
        }
        self.refresh_library(ctx);
        self.start_automatically(ctx);
        #[cfg(not(any(windows, target_os = "macos")))]
        self.update_media_keys();
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn update_media_keys(&self) {
        if let Some(media_keys) = &self.media_keys {
            media_keys.update(self);
        }
    }

    fn handle_window_input(&mut self, ctx: &Context) {
        self.analysis.poll();
        if let Some(save_at) = self.save_interface_at {
            let remaining = save_at.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.save_interface();
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if !self.settings_open && self.info_page.is_none() {
            if self.playlist_dialog.is_none() {
                if !self.karaoke.open
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1))
                {
                    self.set_mini_player(ctx, false);
                    self.info_page = Some(help::Page::Help);
                    return;
                }
                self.player_shortcuts(ctx);
            }
            let dropped = ctx.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|file| file.path.clone())
                    .collect()
            });
            self.open_files(dropped, ctx);
            if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::O)) {
                self.choose_files(ctx);
            }
        }
    }
}

struct DesktopApp {
    state: Arc<Mutex<Desktop>>,
    send: Sender<Message>,
    worker: Option<thread::JoinHandle<()>>,
    #[cfg(windows)]
    media_keys: Option<media_keys::MediaKeys>,
}

impl DesktopApp {
    fn new(
        ctx: &Context,
        app_icon: TextureHandle,
        preferences: Result<Preferences>,
        #[cfg(windows)] native_window: isize,
    ) -> std::io::Result<Self> {
        let (send, receive) = mpsc::channel();
        #[cfg(windows)]
        let media_keys = media_keys::MediaKeys::start(send.clone(), native_window);
        let state = Arc::new(Mutex::new(Desktop::new(
            ctx,
            app_icon,
            preferences,
            send.clone(),
        )));
        let worker_state = state.clone();
        let ctx = ctx.clone();
        let worker = thread::Builder::new()
            .name("rumby-background".into())
            .spawn(move || Self::run_background(&worker_state, receive, &ctx))?;
        Ok(Self {
            state,
            send,
            worker: Some(worker),
            #[cfg(windows)]
            media_keys,
        })
    }

    fn run_background(state: &Mutex<Desktop>, receive: Receiver<Message>, ctx: &Context) {
        const PLAYBACK_POLL: Duration = Duration::from_millis(100);
        // The compositor can suspend rendering on an inactive virtual desktop.
        let mut delay = Some(Duration::ZERO);
        loop {
            let message = match delay {
                Some(delay) => match receive.recv_timeout(delay) {
                    Ok(message) => Some(message),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                },
                None => match receive.recv() {
                    Ok(message) => Some(message),
                    Err(_) => return,
                },
            };
            if matches!(message, Some(Message::Shutdown)) {
                return;
            }
            delay = {
                let mut desktop = state.lock().unwrap();
                if let Some(message) = message {
                    desktop.handle_message(message, ctx);
                }
                desktop.update_background(ctx);
                let sync = desktop
                    .next_sync
                    .into_iter()
                    .chain(
                        (!desktop.sync_busy())
                            .then(|| desktop.sources.next_retry())
                            .flatten(),
                    )
                    .min()
                    .map(|next| next.saturating_duration_since(Instant::now()));
                sync.into_iter()
                    .chain(desktop.playback.running().then_some(PLAYBACK_POLL))
                    .min()
            };
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    fn stop_worker(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.send.send(Message::Shutdown);
            let _ = worker.join();
        }
    }

    fn settings_window(&self, ctx: &Context) {
        if !self.state.lock().unwrap().settings_open {
            return;
        }
        // Release the state before eframe presents the native window.
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("rumby-settings"),
            egui::ViewportBuilder::default()
                .with_title(tr("Réglages de Rumby"))
                .with_app_id("Rumby")
                .with_inner_size([1080.0, 740.0])
                .with_min_inner_size([760.0, 480.0]),
            |ui, _| self.state.lock().unwrap().show_settings(ui),
        );
    }
}

impl Drop for DesktopApp {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl eframe::App for DesktopApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let mut desktop = self.state.lock().unwrap();
        desktop.handle_window_input(ctx);
        #[cfg(windows)]
        if let Some(media_keys) = &self.media_keys {
            media_keys.update(&desktop);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_worker();
        let mut desktop = self.state.lock().unwrap();
        desktop.save_interface();
        if let Err(error) = desktop.save_listening_session() {
            eprintln!("Impossible d’enregistrer la session de lecture Rumby · {error}");
        }
        desktop.playback.stop();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        {
            let mut desktop = self.state.lock().unwrap();
            desktop.remember_window_size(ui.ctx());
            desktop.show(ui);
            #[cfg(not(any(windows, target_os = "macos")))]
            desktop.update_media_keys();
        }
        self.player_windows(ui.ctx());
        self.settings_window(ui.ctx());
        self.show_artwork_window(ui.ctx());
        #[cfg(windows)]
        if let Some(media_keys) = &self.media_keys {
            media_keys.update(&self.state.lock().unwrap());
        }
    }
}
