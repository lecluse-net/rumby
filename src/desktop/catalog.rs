use crate::desktop::i18n::{msg, tr};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::library::{CoverKey, Item, Page, Query, Server};
use super::preferences::Folders;
use crate::Result;
use crate::source::EmbyHttpError;

const SYNC_PAGE_SIZE: usize = 500;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub(super) artists: Vec<Item>,
    pub(super) albums: Vec<Item>,
    pub(super) tracks: Vec<Item>,
    pub(super) playlists: Vec<Item>,
    pub(super) playlist_tracks: BTreeMap<String, Vec<Item>>,
    #[serde(default)]
    cover_fallbacks: BTreeMap<String, CoverKey>,
}

impl Catalog {
    pub fn fetch(
        server: &Server,
        folders: Option<&Folders>,
        stopped: &AtomicBool,
        progress: impl Fn(String),
    ) -> Result<Self> {
        let mut catalog = Self::default();
        let query = Query::Tracks {
            artist: None,
            album: None,
            search: String::new(),
            genre: None,
            year: None,
            quality: None,
        };
        if let Some(folders) = folders {
            let mut seen = HashSet::new();
            for (folder, name) in folders {
                let tracks = all_in_folder(
                    server,
                    query.clone(),
                    Some(folder),
                    stopped,
                    |done, total| {
                        progress(msg!(
                            "Importation Emby · {name} · {} titres",
                            [name],
                            tally(done, total)
                        ));
                    },
                )?;
                catalog.tracks.extend(
                    tracks
                        .into_iter()
                        .filter(|item| seen.insert(item.id.clone())),
                );
            }
        } else {
            catalog.tracks = all(server, query, stopped, |done, total| {
                progress(msg!("Importation Emby · {} titres", [], tally(done, total)));
            })?;
        }
        if folders.is_none() || !catalog.tracks.is_empty() {
            catalog.artists = all(server, Query::Artists, stopped, |_, _| {})?;
            catalog.albums = all(server, Query::Albums(None), stopped, |_, _| {})?;
            if folders.is_some() {
                catalog.retain_linked_metadata();
            }
        }
        let allowed = folders.map(|_| catalog.track_ids());
        (catalog.playlists, catalog.playlist_tracks) =
            fetch_playlists(server, allowed.as_ref(), stopped, |done, total| {
                progress(msg!("Playlists Emby · {} titres", [], tally(done, total)))
            })?;
        inherit_album_tags(&catalog.albums, &mut catalog.tracks);
        catalog.cover_fallbacks = attach_album_covers(
            &mut catalog.albums,
            &mut catalog.tracks,
            &mut catalog.playlist_tracks,
        );
        Ok(catalog)
    }

    fn retain_linked_metadata(&mut self) {
        let albums: HashSet<_> = self
            .tracks
            .iter()
            .filter_map(|track| track.album_id.as_deref())
            .collect();
        self.albums
            .retain(|album| albums.contains(album.id.as_str()));
        let mut artist_ids = HashSet::new();
        let mut artist_names = HashSet::new();
        for item in self.tracks.iter().chain(&self.albums) {
            for (entries, names) in [
                (
                    item.artist_items.as_deref(),
                    item.artists.as_deref().unwrap_or_default(),
                ),
                (item.album_artists.as_deref(), item.album_artist.as_slice()),
            ] {
                if let Some(entries) = entries.filter(|entries| !entries.is_empty()) {
                    artist_ids.extend(entries.iter().map(|artist| artist.id.as_str()));
                } else {
                    artist_names.extend(names.iter().map(|name| name.trim().to_lowercase()));
                }
            }
        }
        self.artists.retain(|artist| {
            artist_ids.contains(artist.id.as_str())
                || artist_names.contains(&artist.name.trim().to_lowercase())
        });
    }

    pub fn track_ids(&self) -> HashSet<&str> {
        self.tracks.iter().map(|item| item.id.as_str()).collect()
    }

    pub fn scoped_playlists(&self, server: &Server) -> Result<Vec<Item>> {
        let (playlists, _) = fetch_playlists(
            server,
            Some(&self.track_ids()),
            &AtomicBool::new(false),
            |_, _| {},
        )?;
        Ok(playlists)
    }

    // Live Emby results replace the server snapshot, leaving mixes and other sources intact.
    pub fn include_other_playlists(&self, page: &mut Page) {
        page.items.extend(
            self.playlists
                .iter()
                .filter(|item| item.id.contains(':'))
                .cloned(),
        );
        page.total_record_count = Some(page.items.len());
    }

    pub fn scoped_playlist(&self, server: &Server, id: String) -> Result<Option<Vec<Item>>> {
        let entries = all(
            server,
            Query::Playlist(id),
            &AtomicBool::new(false),
            |_, _| {},
        )?;
        let mut visible = visible_playlist(entries, Some(&self.track_ids()));
        if let Some(entries) = &mut visible {
            self.enrich_playlist(entries);
        }
        Ok(visible)
    }

    pub fn view(&self, query: Query) -> Page {
        let playlist = matches!(query, Query::Playlist(_));
        let mut items: Vec<_> = self.query(query).into_iter().cloned().collect();
        if playlist {
            self.enrich_playlist(&mut items);
        }
        Page {
            total_record_count: Some(items.len()),
            items,
        }
    }

    pub fn enrich_playlist(&self, entries: &mut [Item]) {
        if entries.iter().all(|entry| {
            entry.year().is_some()
                && entry
                    .genres
                    .as_ref()
                    .is_some_and(|genres| !genres.is_empty())
        }) {
            return;
        }
        let tracks: HashMap<_, _> = self
            .tracks
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        for entry in entries {
            if let Some(track) = tracks.get(entry.id.as_str()) {
                if entry.genres.as_ref().is_none_or(Vec::is_empty) {
                    entry.genres = track.genres.clone();
                }
                if entry.year().is_none() {
                    entry.production_year = track.year();
                }
            }
        }
    }

    pub fn query(&self, query: Query) -> Vec<&Item> {
        match query {
            Query::Artists => self.artists.iter().collect(),
            Query::Playlists => self.playlists.iter().collect(),
            Query::Playlist(id) => self
                .playlist_tracks
                .get(&id)
                .into_iter()
                .flatten()
                .collect(),
            Query::Albums(None) => self.albums.iter().collect(),
            Query::Albums(Some(id)) => {
                let name = self.artist_name(&id);
                let related: HashSet<_> = self
                    .tracks
                    .iter()
                    .filter(|track| by_artist(track, &id, name))
                    .filter_map(|item| item.album_id.as_deref())
                    .collect();
                self.albums
                    .iter()
                    .filter(|item| by_artist(item, &id, name) || related.contains(item.id.as_str()))
                    .collect()
            }
            Query::Tracks {
                artist,
                album,
                search,
                genre,
                year,
                quality,
            } => {
                let name = artist.as_deref().and_then(|id| self.artist_name(id));
                let search = search.to_lowercase();
                let genre = genre.map(|genre| genre.to_lowercase());
                let mut items: Vec<_> =
                    self.tracks
                        .iter()
                        .filter(|item| {
                            let in_album = album
                                .as_ref()
                                .is_none_or(|id| item.album_id.as_ref() == Some(id));
                            let by_selected_artist = album.is_some()
                                || artist.as_ref().is_none_or(|id| by_artist(item, id, name));
                            let in_genre = genre.as_ref().is_none_or(|genre| {
                                item.genres.as_ref().is_some_and(|values| {
                                    values
                                        .iter()
                                        .any(|value| value.trim().to_lowercase() == *genre)
                                })
                            });
                            in_album
                                && in_genre
                                && year.is_none_or(|year| item.year() == Some(year))
                                && quality.is_none_or(|quality| quality.matches(item))
                                && by_selected_artist
                                && (search.is_empty()
                                    || item.name.to_lowercase().contains(&search)
                                    || item.album.as_ref().is_some_and(|album| {
                                        album.to_lowercase().contains(&search)
                                    })
                                    || item.artist().to_lowercase().contains(&search))
                        })
                        .collect();
                if album.is_some() {
                    items.sort_by_key(|item| {
                        (
                            item.parent_index_number.unwrap_or_default(),
                            item.index_number.unwrap_or_default(),
                        )
                    });
                }
                items
            }
        }
    }

    pub fn track(&self, id: &str) -> Option<&Item> {
        self.tracks.iter().find(|item| item.id == id)
    }

    pub fn facets(&self) -> (Vec<String>, Vec<u32>) {
        let mut genres = BTreeMap::new();
        let mut years = std::collections::BTreeSet::new();
        for track in &self.tracks {
            for genre in track.genres.iter().flatten() {
                let genre = genre.trim();
                if !genre.is_empty() {
                    genres
                        .entry(genre.to_lowercase())
                        .or_insert_with(|| genre.to_owned());
                }
            }
            if let Some(year) = track.year() {
                years.insert(year);
            }
        }
        (
            genres.into_values().collect(),
            years.into_iter().rev().collect(),
        )
    }

    pub fn artist(&self, id: Option<&str>, name: &str) -> Option<Item> {
        self.artists
            .iter()
            .find(|item| id.map_or_else(|| item.name == name, |id| item.id == id))
            .cloned()
    }

    pub fn album(&self, id: &str) -> Option<Item> {
        self.albums.iter().find(|item| item.id == id).cloned()
    }

    pub fn playlist(&self, id: &str) -> Option<Item> {
        self.playlists.iter().find(|item| item.id == id).cloned()
    }

    fn artist_name(&self, id: &str) -> Option<&str> {
        self.artists
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.name.as_str())
    }

    pub fn cover_fallback(&self, key: &CoverKey) -> Option<CoverKey> {
        self.cover_fallbacks.get(&key.id).cloned()
    }

    fn cover_keys(&self) -> Vec<CoverKey> {
        let mut unique = HashSet::new();
        self.albums
            .iter()
            .chain(&self.artists)
            .chain(&self.tracks)
            .chain(&self.playlists)
            .chain(self.playlist_tracks.values().flatten())
            .filter_map(Item::cover)
            .filter(|cover| unique.insert(cover.clone()))
            .collect()
    }
}

fn inherit_album_tags(albums: &[Item], tracks: &mut [Item]) {
    let album_tags: HashMap<_, _> = albums
        .iter()
        .map(|album| (&album.id, (&album.genres, album.year())))
        .collect();
    for track in tracks {
        if let Some((genres, year)) = track.album_id.as_ref().and_then(|id| album_tags.get(id)) {
            if track.genres.as_ref().is_none_or(Vec::is_empty) {
                track.genres = (*genres).clone();
            }
            if track.year().is_none() {
                track.production_year = *year;
            }
        }
    }
}

fn attach_album_covers(
    albums: &mut [Item],
    tracks: &mut [Item],
    playlists: &mut BTreeMap<String, Vec<Item>>,
) -> BTreeMap<String, CoverKey> {
    let mut representatives = HashMap::<String, CoverKey>::new();
    for track in &*tracks {
        let Some(id) = &track.album_id else {
            continue;
        };
        let primary = track.primary_cover();
        let slot = representatives
            .entry(id.clone())
            .or_insert_with(|| CoverKey::new(&track.id, ""));
        if slot.tag.is_empty()
            && let Some(primary) = primary
        {
            *slot = primary;
        }
    }

    let mut fallbacks = BTreeMap::new();
    let mut album_keys = HashMap::new();
    for album in albums {
        let representative = representatives.remove(&album.id);
        album.cached_cover = match album.primary_cover() {
            Some(mut key) => {
                if let Some(representative) = representative {
                    key.revision = Some(format!("{}:{}", representative.id, representative.tag));
                    fallbacks.insert(album.id.clone(), representative);
                }
                Some(key)
            }
            None => representative,
        };
        if let Some(key) = &album.cached_cover {
            album_keys.insert(album.id.clone(), key.clone());
        }
    }

    for track in tracks.iter_mut().chain(playlists.values_mut().flatten()) {
        if let Some(id) = &track.album_id {
            track.cached_cover = album_keys.get(id).cloned();
        }
    }
    fallbacks
}

fn by_artist(item: &Item, id: &str, name: Option<&str>) -> bool {
    item.album_artists
        .iter()
        .chain(item.artist_items.iter())
        .flatten()
        .any(|artist| artist.id == id)
        || name.is_some_and(|name| {
            item.album_artist.as_deref() == Some(name)
                || item
                    .artists
                    .as_ref()
                    .is_some_and(|names| names.iter().any(|artist| artist == name))
        })
}

type PlaylistEntries = BTreeMap<String, Vec<Item>>;

fn fetch_playlists(
    server: &Server,
    allowed: Option<&HashSet<&str>>,
    stopped: &AtomicBool,
    progress: impl Fn(usize, Option<usize>),
) -> Result<(Vec<Item>, PlaylistEntries)> {
    let mut playlists = Vec::new();
    let mut entries = BTreeMap::new();
    for playlist in all(server, Query::Playlists, stopped, |_, _| {})? {
        if allowed.is_some() && !playlist.is_audio() {
            continue;
        }
        let items = all(
            server,
            Query::Playlist(playlist.id.clone()),
            stopped,
            &progress,
        )?;
        if let Some(items) = visible_playlist(items, allowed) {
            entries.insert(playlist.id.clone(), items);
            playlists.push(playlist);
        }
    }
    Ok((playlists, entries))
}

fn visible_playlist(mut entries: Vec<Item>, allowed: Option<&HashSet<&str>>) -> Option<Vec<Item>> {
    if let Some(allowed) = allowed {
        let had_entries = !entries.is_empty();
        entries.retain(|item| allowed.contains(item.id.as_str()));
        if had_entries && entries.is_empty() {
            return None;
        }
    }
    Some(entries)
}

fn tally(done: usize, total: Option<usize>) -> String {
    total.map_or_else(|| done.to_string(), |total| format!("{done}/{total}"))
}

pub fn all(
    server: &Server,
    query: Query,
    stopped: &AtomicBool,
    progress: impl Fn(usize, Option<usize>),
) -> Result<Vec<Item>> {
    all_in_folder(server, query, None, stopped, progress)
}

fn all_in_folder(
    server: &Server,
    query: Query,
    parent: Option<&str>,
    stopped: &AtomicBool,
    progress: impl Fn(usize, Option<usize>),
) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let mut start = 0;
    let mut previous_page = None;
    let ordered_duplicates = matches!(query, Query::Playlist(_));
    let mut seen_ids = HashSet::new();
    loop {
        if stopped.load(Ordering::Relaxed) {
            return Err(tr("Synchronisation interrompue.").into());
        }
        let Page {
            items: page,
            total_record_count: total,
        } = server.page_in_folder(query.clone(), start, SYNC_PAGE_SIZE, true, parent)?;
        let count = page.len();
        if count == 0 {
            if total.is_some_and(|total| start < total) {
                return Err(
                    tr("Emby a interrompu la pagination avant la fin de la collection.").into(),
                );
            }
            break;
        }
        let keys: Vec<_> = page
            .iter()
            .map(|item| (item.id.clone(), item.playlist_item_id.clone()))
            .collect();
        if previous_page.as_ref() == Some(&keys)
            && (!ordered_duplicates || total.is_none() || keys.iter().any(|(_, id)| id.is_some()))
        {
            return Err(tr("Emby a répété la même page du catalogue.").into());
        }
        previous_page = Some(keys);
        items.extend(
            page.into_iter()
                .filter(|item| ordered_duplicates || seen_ids.insert(item.id.clone())),
        );
        start += count;
        progress(start, total);
        if total.is_some_and(|total| start >= total) {
            break;
        }
    }
    if !ordered_duplicates && items.len() != start {
        return Err(tr(
            "Emby a modifié le catalogue pendant l’importation. La synchronisation sera réessayée.",
        )
        .into());
    }
    if let Query::Tracks {
        quality: Some(quality),
        ..
    } = query
    {
        items.retain(|item| quality.matches(item));
    }
    Ok(items)
}

#[derive(Clone, Eq, PartialEq)]
pub struct Cache {
    path: PathBuf,
    scope: Option<String>,
}

impl Cache {
    #[cfg(test)]
    pub(super) fn fixture(path: PathBuf) -> Self {
        Self { path, scope: None }
    }

    pub fn for_server(server: &Server) -> Result<Self> {
        let root =
            crate::platform::cache_root().ok_or(tr("Dossier du cache local introuvable."))?;
        Ok(Self {
            path: root
                .join("rumby")
                .join(format!("catalog-{}.sqlite3", server.account_key())),
            scope: None,
        })
    }

    pub(super) fn shared(id: Option<&str>) -> Result<Self> {
        let root =
            crate::platform::cache_root().ok_or(tr("Dossier du cache local introuvable."))?;
        Ok(Self {
            path: root.join("rumby").join(match id {
                Some(id) if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                    format!("catalog-{id}.sqlite3")
                }
                _ => "catalog.sqlite3".into(),
            }),
            scope: None,
        })
    }

    pub fn with_folders(mut self, folders: Option<&Folders>) -> Self {
        self.scope = folders.map(|folders| {
            let mut hash = Sha256::new();
            for id in folders.keys() {
                hash.update(id.as_bytes());
                hash.update([0]);
            }
            format!("{:x}", hash.finalize())
        });
        self
    }

    fn open(&self) -> Result<Connection> {
        crate::platform::private_directory(self.path.parent().unwrap())?;
        crate::platform::private_file()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.path)?;
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        Ok(db)
    }

    pub(super) fn index(&self) -> Result<Connection> {
        let db = self.open()?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS tracks (
                source TEXT NOT NULL, id BLOB NOT NULL, stamp TEXT NOT NULL,
                data BLOB NOT NULL, PRIMARY KEY (source,id)
             );
             CREATE TABLE IF NOT EXISTS local_lyrics (
                source TEXT NOT NULL, id BLOB NOT NULL, audio TEXT NOT NULL,
                stamp TEXT NOT NULL, available INTEGER NOT NULL, online TEXT,
                PRIMARY KEY (source,id)
             );
             CREATE TABLE IF NOT EXISTS snapshot (
                id INTEGER PRIMARY KEY CHECK (id = 1), data BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS scoped_snapshot (
                scope TEXT PRIMARY KEY, data BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS cover (
                id TEXT PRIMARY KEY, tag TEXT NOT NULL, data BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS detail (
                id TEXT PRIMARY KEY, data BLOB NOT NULL
             );",
        )?;
        Ok(db)
    }

    pub fn load(&self) -> Result<Option<Catalog>> {
        let db = self.index()?;
        let row: Option<Vec<u8>> = match &self.scope {
            Some(scope) => db.query_row(
                "SELECT data FROM scoped_snapshot WHERE scope = ?1",
                [scope],
                |row| row.get(0),
            ),
            None => db.query_row("SELECT data FROM snapshot WHERE id = 1", [], |row| {
                row.get(0)
            }),
        }
        .optional()?;
        Ok(row.as_deref().map(serde_json::from_slice).transpose()?)
    }

    pub fn save(&self, catalog: &Catalog) -> Result<bool> {
        let data = serde_json::to_vec(catalog)?;
        let db = self.open()?;
        let changed = match &self.scope {
            Some(scope) => db.execute(
                "INSERT INTO scoped_snapshot (scope, data) VALUES (?1, ?2)
                 ON CONFLICT(scope) DO UPDATE SET data = excluded.data WHERE scoped_snapshot.data != excluded.data",
                params![scope, data],
            )?,
            None => db.execute(
                "INSERT INTO snapshot (id, data) VALUES (1, ?1)
                 ON CONFLICT(id) DO UPDATE SET data = excluded.data WHERE snapshot.data != excluded.data",
                params![data],
            )?,
        };
        Ok(changed > 0)
    }

    pub fn detail(&self, id: &str) -> Result<Option<serde_json::Value>> {
        let data: Option<Vec<u8>> = self
            .open()?
            .query_row(
                "SELECT data FROM detail WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.as_deref().map(serde_json::from_slice).transpose()?)
    }

    pub fn store_detail(&self, id: &str, detail: &serde_json::Value) -> Result<()> {
        self.open()?.execute(
            "INSERT INTO detail (id, data) VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data WHERE detail.data != excluded.data",
            params![id, serde_json::to_vec(detail)?],
        )?;
        Ok(())
    }

    pub fn cover(&self, key: &CoverKey) -> Result<Option<Vec<u8>>> {
        Ok(self
            .open()?
            .query_row(
                "SELECT data FROM cover WHERE id = ?1 AND tag = ?2",
                params![key.id, key.cache_tag().as_ref()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn store_cover(&self, key: &CoverKey, bytes: &[u8]) -> Result<()> {
        store_cover(&self.open()?, key, bytes)
    }

    pub fn sync_covers(
        &self,
        catalog: &Catalog,
        server: &Server,
        stopped: &AtomicBool,
        progress: impl Fn(usize, usize) + Sync,
    ) -> Result<()> {
        let db = self.open()?;
        let mut statement = db.prepare("SELECT id, tag, length(data) > 0 FROM cover")?;
        let stored = statement
            .query_map([], |row| {
                Ok((
                    (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                    row.get::<_, bool>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        let missing: Vec<_> = catalog
            .cover_keys()
            .into_iter()
            .filter_map(|key| {
                let fallback = catalog.cover_fallback(&key);
                match stored.get(&(key.id.clone(), key.cache_tag().into_owned())) {
                    Some(true) => None,
                    Some(false) if fallback.is_none() => None,
                    previous => Some((key, fallback, previous.is_some())),
                }
            })
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let count = missing.len();
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let failed = AtomicUsize::new(0);
        progress(0, count);
        thread::scope(|scope| {
            let workers: Vec<_> = (0..2.min(count))
                .map(|_| {
                    scope.spawn(|| -> std::result::Result<(), String> {
                        let db = self.open().map_err(|err| err.to_string())?;
                        while !stopped.load(Ordering::Relaxed) {
                            let Some((key, fallback, missing_primary)) =
                                missing.get(next.fetch_add(1, Ordering::Relaxed))
                            else {
                                break;
                            };
                            match download_cover_bytes(
                                server,
                                key,
                                fallback.as_ref(),
                                *missing_primary,
                            ) {
                                Ok(bytes) => {
                                    store_cover(&db, key, &bytes).map_err(|err| err.to_string())?
                                }
                                Err(error)
                                    if crate::source::transient_error(error.as_ref())
                                        || error
                                            .downcast_ref::<EmbyHttpError>()
                                            .is_some_and(|e| matches!(e.0, 401 | 403)) =>
                                {
                                    // The request exhausted its retries. Defer the batch instead of
                                    // paying the same network timeout for every missing image.
                                    next.store(count, Ordering::Relaxed);
                                    break;
                                }
                                Err(_) => {
                                    failed.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                            if completed.is_multiple_of(50) || completed == count {
                                progress(completed, count);
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            for worker in workers {
                worker
                    .join()
                    .map_err(|_| tr("Importation des pochettes interrompue."))??;
            }
            Ok::<(), Box<dyn std::error::Error>>(())
        })?;
        if stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
        let failed = failed.load(Ordering::Relaxed) + (count - done.load(Ordering::Relaxed));
        if failed > 0 {
            return Err(msg!(
                "{failed} pochettes seront réessayées à la prochaine synchronisation.",
                [failed]
            )
            .into());
        }
        Ok(())
    }
}

fn store_cover(db: &Connection, key: &CoverKey, bytes: &[u8]) -> Result<()> {
    db.execute(
        "INSERT INTO cover (id, tag, data) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET tag = excluded.tag, data = excluded.data
         WHERE cover.tag != excluded.tag OR cover.data != excluded.data",
        params![key.id, key.cache_tag().as_ref(), bytes],
    )?;
    Ok(())
}

pub fn cover_bytes(
    server: &Server,
    key: &CoverKey,
    fallback: Option<&CoverKey>,
    missing_primary: bool,
) -> Option<Vec<u8>> {
    download_cover_bytes(server, key, fallback, missing_primary).ok()
}

fn download_cover_bytes(
    server: &Server,
    key: &CoverKey,
    fallback: Option<&CoverKey>,
    missing_primary: bool,
) -> Result<Vec<u8>> {
    let primary = if missing_primary {
        Vec::new()
    } else {
        fetch_image(server, key)?
    };
    if primary.is_empty()
        && let Some(fallback) = fallback
    {
        return fetch_image(server, fallback)
            .map(|bytes| if bytes.is_empty() { vec![0] } else { bytes });
    }
    Ok(primary)
}

fn fetch_image(server: &Server, key: &CoverKey) -> Result<Vec<u8>> {
    match server.download_cover(key) {
        Ok(bytes) if bytes.starts_with(b"\xff\xd8") || bytes.starts_with(b"\x89PNG\r\n\x1a\n") => {
            Ok(bytes)
        }
        Err(err)
            if err
                .downcast_ref::<EmbyHttpError>()
                .is_some_and(|err| err.0 == 404) =>
        {
            Ok(Vec::new())
        }
        Ok(_) => Err(std::io::Error::from(std::io::ErrorKind::InvalidData).into()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::desktop::filters::{AudioFormat, BitrateBand, QualityCriteria, QualityFilter};
    use crate::desktop::{ListingPage, Slot};

    #[test]
    fn quality_filter_reads_past_nonmatching_pages_and_composes_with_catalog_filters() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let tracks = serde_json::json!([
            {"Id":"1", "Name":"Un titre", "Container":"ogg", "Bitrate":192000},
            {"Id":"2", "Name":"Un titre", "Container":"mp3", "Bitrate":256000, "Genres":["Jazz"], "ProductionYear":2001}
        ]);
        let fixture_tracks = tracks.clone();
        let fixture = thread::spawn(move || {
            for start in [0, 1] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let request = BufReader::new(&stream).lines().next().unwrap().unwrap();
                assert!(request.starts_with("GET /Items?"));
                assert!(request.contains(&format!("StartIndex={start}&Limit=500")));
                assert!(request.contains("Genres=Jazz"));
                assert!(request.contains("Container%2CAudioCodec%2CBitrate%2CMediaStreams%2CSize"));
                let reply = serde_json::json!({
                    "Items": [fixture_tracks[start]], "TotalRecordCount": 2
                })
                .to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });
        let server = Server::from_settings(&format!("http://{addr}"), "test-token", "").unwrap();
        let query = Query::Tracks {
            artist: None,
            album: None,
            search: "titre".into(),
            genre: Some("Jazz".into()),
            year: Some(2001),
            quality: Some(QualityFilter {
                format: AudioFormat::Mp3,
                criteria: QualityCriteria::Bitrate(BitrateBand::Medium),
            }),
        };
        let live = all(&server, query.clone(), &AtomicBool::new(false), |_, _| {}).unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, "2");
        fixture.join().unwrap();

        let catalog = Catalog {
            tracks: serde_json::from_value(tracks).unwrap(),
            ..Default::default()
        };
        let mut unfiltered = query.clone();
        let Query::Tracks { quality, .. } = &mut unfiltered else {
            unreachable!();
        };
        let selected = quality.take();
        let narrow = ListingPage::new(Slot::Tracks, catalog.view(unfiltered.clone()), selected);
        assert_eq!(narrow.qualities.len(), 2);
        assert!(
            narrow
                .qualities
                .iter()
                .all(|quality| quality.format == AudioFormat::Mp3)
        );

        let Query::Tracks { genre, year, .. } = &mut unfiltered else {
            unreachable!();
        };
        *genre = None;
        *year = None;
        let broad = ListingPage::new(Slot::Tracks, catalog.view(unfiltered), selected);
        assert_eq!(broad.page.items, live);
        assert!(
            broad
                .qualities
                .iter()
                .any(|quality| quality.format == AudioFormat::Ogg)
        );

        let page = catalog.view(query);
        assert_eq!(page.total_record_count, Some(1));
        assert_eq!(page.items, live);
    }

    #[test]
    fn refreshing_emby_after_a_copy_keeps_the_local_original() {
        let playlist = |id: &str| Item {
            id: id.into(),
            ..Default::default()
        };
        let catalog = Catalog {
            playlists: vec![
                playlist("old"),
                playlist("mix:Jazz"),
                playlist("server:other:list"),
            ],
            ..Default::default()
        };
        let mut page = Page {
            items: vec![playlist("new")],
            total_record_count: Some(1),
        };
        catalog.include_other_playlists(&mut page);
        assert_eq!(page.total_record_count, Some(3));
        assert_eq!(
            page.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["new", "mix:Jazz", "server:other:list"]
        );
    }

    #[test]
    fn playlist_pagination_keeps_order_and_duplicate_tracks() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let fixture = thread::spawn(move || {
            for start in [0, 2, 4, 5] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let request = BufReader::new(&stream).lines().next().unwrap().unwrap();
                assert!(request.starts_with("GET /Playlists/list/Items?"));
                assert!(request.contains("Fields=Path"));
                assert!(request.contains(&format!("StartIndex={start}&Limit=500")));
                let ids = ["track-1", "track-1", "track-2", "track-3", "track-1"];
                let reply = serde_json::json!({
                    "Items": ids.iter().skip(start).take(2).enumerate().map(|(i, id)| serde_json::json!({
                        "Id": id, "Name": "Test", "PlaylistItemId": format!("entry-{}", start+i)
                    })).collect::<Vec<_>>()
                }).to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
            }
        });
        let server = Server::from_settings(&format!("http://{addr}"), "test-token", "").unwrap();
        let entries = all(
            &server,
            Query::Playlist("list".into()),
            &AtomicBool::new(false),
            |_, _| {},
        )
        .unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["track-1", "track-1", "track-2", "track-3", "track-1"]
        );
        fixture.join().unwrap();
    }

    #[test]
    #[ignore = "set RUMBY_TEST_SCRATCH to an explicit scratch directory"]
    fn snapshot_reimport_is_idempotent_and_updates_tags() {
        let scratch = PathBuf::from(env::var_os("RUMBY_TEST_SCRATCH").unwrap());
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder = scratch.join(format!("rumby-cache-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let result = (|| -> Result<()> {
            let cache = Cache {
                path: folder.join("catalog.sqlite3"),
                scope: None,
            };
            assert!(cache.load()?.is_none());
            let mut model = Catalog {
                tracks: vec![Item {
                    id: "42".into(),
                    name: "Ancien titre".into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            assert!(cache.save(&model)?);
            assert!(!cache.save(&model)?);
            model.tracks[0].name = "Titre corrigé".into();
            assert!(cache.save(&model)?);
            let loaded = cache.load()?.unwrap();
            let found = loaded.view(Query::Tracks {
                artist: None,
                album: None,
                search: "corrigé".into(),
                genre: None,
                year: None,
                quality: None,
            });
            assert_eq!(found.items.len(), 1);
            assert_eq!(found.items[0].id, "42");
            let art = CoverKey::new("image42", "tag-1");
            cache.store_cover(&art, b"jpeg")?;
            assert_eq!(cache.cover(&art)?.as_deref(), Some(b"jpeg".as_slice()));
            assert!(cache.cover(&CoverKey::new("image42", "tag-2"))?.is_none());
            let scoped = cache
                .clone()
                .with_folders(Some(&Folders::from([("music".into(), "Musique".into())])));
            assert!(scoped.load()?.is_none());
            assert!(scoped.save(&Catalog::default())?);
            assert!(scoped.load()?.unwrap().track("42").is_none());
            assert!(cache.load()?.unwrap().track("42").is_some());
            assert_eq!(scoped.cover(&art)?.as_deref(), Some(b"jpeg".as_slice()));
            Ok(())
        })();
        std::fs::remove_dir_all(&folder).unwrap();
        result.unwrap();
    }
}
