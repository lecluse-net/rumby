use crate::desktop::i18n::{msg, tr};
mod editor;
pub(super) mod local;
mod providers;
mod view;

use super::{
    Cache, Desktop, Item, Message, Preferences, SyncFailure, Track, TrackSource, preferences,
};
use crate::{Result, source::Request};
use eframe::egui::Context;
pub(crate) use providers::Config;
use providers::Kind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Instant;

fn remote_config(source: &str) -> Result<Config> {
    let mut config = Preferences::load()?
        .sources
        .into_iter()
        .find(|c| c.key() == source)
        .filter(Config::indexed)
        .ok_or(tr("Source supprimée ou indisponible."))?;
    if let Some(server) = config.server() {
        config.address = if server.emby.base.ends_with("/emby") {
            server.emby.base
        } else {
            server.connect()?.emby.base
        };
    }
    Ok(config)
}

pub(crate) fn resolve(source: &str, id: &str) -> Result<Request> {
    remote_config(source)?.stream(id)
}

pub(super) fn remote_cover(source: &str, id: &str) -> Option<Vec<u8>> {
    remote_config(source).ok()?.cover_bytes(id)
}

impl Preferences {
    pub(super) fn import_emby(&mut self) {
        if self.address.trim().is_empty() || self.token.trim().is_empty() {
            return;
        }
        let mut config = Config {
            enabled: true,
            kind: Kind::Emby,
            name: "Emby".into(),
            address: self.address.trim().into(),
            token: self.token.trim().into(),
            user: self.user.trim().into(),
            automation: Default::default(),
        };
        let Some(server) = config.server() else {
            return;
        };
        config.address = server.emby.base.clone();
        self.catalog_id.get_or_insert_with(|| server.account_key());
        self.address.clear();
        self.user.clear();
        self.token.clear();

        if self.sources.iter().any(|c| c.key() == config.key()) {
            return;
        }
        let mut number = 2;
        while self
            .sources
            .iter()
            .any(|c| c.name.trim().eq_ignore_ascii_case(&config.name))
        {
            config.name = format!("Emby {number}");
            number += 1;
        }
        self.sources.push(config);
    }
}

fn emby_rows(key: &str, items: &[Item]) -> Vec<Entry> {
    items
        .iter()
        .map(|item| {
            let mut row = Entry::item(item);
            row.track.source = TrackSource::Remote(key.into(), item.id.clone());
            row.track.source_id = Some(key.into());
            // IDs used by the server-specific navigation must never resolve on another server.
            row.provider_art = row.track.cover.take();
            row.track.album_id = None;
            row.track.artist_id = None;
            row
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) track: Track,
    codec: String,
    bits: u64,
    rate: u64,
    kbps: u64,
    disc: u64,
    number: u64,
    pub(super) genre: String,
    pub(super) year: Option<u32>,
    release: String,
    recording: String,
    title_from_file: bool,
    pub(super) art: Option<String>,
}

impl Record {
    fn entry(self) -> Entry {
        let mut row = Entry::new(self.track, &self.codec, self.bits, self.rate, self.kbps);
        if matches!(row.track.source, TrackSource::Remote(..)) {
            row.provider_art = row.track.cover.take();
        }
        row.number = (self.disc, self.number);
        row.art = self.art;
        row.genre = self.genre;
        row.year = self.year;
        row
    }
}

fn records(db: &rusqlite::Connection, key: &str) -> Result<Vec<Record>> {
    let mut stmt = db.prepare("SELECT data FROM tracks WHERE source=?1")?;
    stmt.query_map([key], |r| r.get::<_, Vec<u8>>(0))?
        .map(|row| Ok(serde_json::from_slice(&row?)?))
        .collect()
}

pub(super) fn stored_track(cache: &Cache, track: &Track) -> Option<Record> {
    let id = serde_json::to_vec(&track.source).ok()?;
    let key = track.source_id.as_ref()?;
    let data: Vec<u8> = cache
        .index()
        .ok()?
        .query_row(
            "SELECT data FROM tracks WHERE source=?1 AND id=?2",
            rusqlite::params![key, id],
            |row| row.get(0),
        )
        .ok()?;
    serde_json::from_slice(&data).ok()
}

fn write_record(db: &rusqlite::Connection, key: &str, r: &Record, stamp: &str) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO tracks(source,id,stamp,data) VALUES (?1,?2,?3,?4)",
        rusqlite::params![
            key,
            serde_json::to_vec(&r.track.source)?,
            stamp,
            serde_json::to_vec(r)?
        ],
    )?;
    Ok(())
}

fn store_rows(cache: &Cache, key: &str, rows: &[Entry], account: Option<&str>) -> Result<()> {
    let mut db = cache.index()?;
    let tx = db.transaction()?;
    tx.execute("DELETE FROM tracks WHERE source=?1", [key])?;
    if let Some(account) = account {
        tx.execute(
            "DELETE FROM tracks WHERE source=?1",
            [format!("primary:{account}")],
        )?;
    }
    for row in rows {
        let mut track = row.track.clone();
        track.source_id = Some(key.into());
        track.cover = row.provider_art.clone();
        let record = Record {
            track,
            codec: row.format.split(" · ").next().unwrap_or_default().into(),
            bits: row.quality.1,
            rate: row.quality.2,
            kbps: row.quality.3,
            disc: row.number.0,
            number: row.number.1,
            genre: row.genre.clone(),
            year: row.year,
            release: String::new(),
            recording: String::new(),
            title_from_file: false,
            art: row.art.clone(),
        };
        write_record(&tx, key, &record, "")?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) struct Entry {
    provider_art: Option<super::CoverKey>,
    track: Track,
    art: Option<String>,
    genre: String,
    year: Option<u32>,
    quality: (bool, u64, u64, u64),
    format: String,
    number: (u64, u64),
}
impl Entry {
    pub(super) fn item(item: &Item) -> Self {
        let (bits, rate) = item.audio_resolution();
        let mut row = Self::new(
            Track::from(item),
            item.audio_codec()
                .or(item.container.as_deref())
                .unwrap_or_default(),
            bits.unwrap_or_default().into(),
            rate.unwrap_or_default().into(),
            item.audio_bitrate().unwrap_or_default() / 1000,
        );
        row.genre = item.genres.as_deref().unwrap_or_default().join("/");
        row.year = item.year();
        row.number = (
            item.parent_index_number.unwrap_or_default().into(),
            item.index_number.unwrap_or_default().into(),
        );
        row
    }

    fn new(track: Track, codec: &str, bits: u64, rate: u64, kbps: u64) -> Self {
        let mut format = codec.to_uppercase();
        let lossless = matches!(
            format.as_str(),
            "ALAC" | "FLAC" | "WAV" | "AIFF" | "APE" | "DSF" | "DFF"
        ) || format.starts_with("PCM");
        if bits > 0 && rate > 0 {
            format.push_str(&format!(" · {bits} bits / {} kHz", rate as f64 / 1000.));
        } else if kbps > 0 {
            format.push_str(&format!(" · {kbps} kb/s"));
        }
        Self {
            track,
            art: None,
            provider_art: None,
            genre: String::new(),
            year: None,
            quality: (lossless, bits, rate, kbps),
            format,
            number: (0, 0),
        }
    }
}

pub(super) struct ServerPlaylist {
    id: String,
    name: String,
    tracks: Vec<String>,
}

fn server_playlists(catalog: &super::Catalog) -> Vec<ServerPlaylist> {
    catalog
        .playlists
        .iter()
        .map(|p| ServerPlaylist {
            id: p.id.clone(),
            name: p.name.clone(),
            tracks: catalog
                .playlist_tracks
                .get(&p.id)
                .into_iter()
                .flatten()
                .map(|t| t.id.clone())
                .collect(),
        })
        .collect()
}

#[derive(Default)]
struct Collection {
    playlists: Vec<ServerPlaylist>,
    job: Option<local::Job>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    name: String,
    rows: Vec<Entry>,
    loading: bool,
    error: Option<String>,
    retry_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
struct Reference {
    collection: String,
    source: TrackSource,
}
type Mixes = BTreeMap<String, Vec<Reference>>;

#[derive(Default)]
pub(super) struct Sources {
    pub cache: Option<Cache>,
    editor: editor::Editor,
    pub library: Option<std::sync::Arc<super::Catalog>>,
    pub configs: Vec<Config>,
    pub draft: Vec<Config>,
    collections: BTreeMap<String, Collection>,
    generation: u64,
    pending: VecDeque<Config>,
    mixes: Mixes,
    pub mix_error: Option<String>,
    pub new_mix: String,
    pub dirty: bool,
}

impl Sources {
    pub fn new(configs: Vec<Config>) -> Self {
        let mut state = Self {
            configs,
            ..Default::default()
        };
        match preferences::config_file("mixes.json").and_then(|path| preferences::load_json(&path))
        {
            Ok(mixes) => {
                state.mixes = mixes;
                state.migrate_mixes();
            }
            Err(e) => state.mix_error = Some(msg!("Playlists illisibles · {e}", [e])),
        }
        state
    }

    fn migrate_mixes(&mut self) {
        for config in &self.configs {
            let Some(server) = config.server() else {
                continue;
            };
            let old = format!("primary:{}", server.account_key());
            let key = config.key();
            for entry in self.mixes.values_mut().flatten() {
                if entry.collection == old
                    && let TrackSource::Emby(id) = &entry.source
                {
                    entry.source = TrackSource::Remote(key.clone(), id.clone());
                    entry.collection = key.clone();
                }
            }
        }
    }

    fn schedule(&mut self, configs: Vec<Config>, primary: Option<&str>, primary_busy: bool) {
        self.pending.clear();
        for config in configs {
            let key = config.key();
            let collection = self.collections.entry(key).or_default();
            collection.name = config.name.clone();
            collection.retry_at = None;
            let account = config.server().map(|s| s.account_key());
            if account.is_some() && account.as_deref() == primary {
                collection.loading = false;
                collection.error = None;
                // A connection automatically starts the selected Emby import.
                if !primary_busy {
                    self.pending.push_front(config);
                }
                continue;
            }
            if config.kind == Kind::Folder && collection.loading {
                if let Some(job) = &collection.job
                    && job.automation != config.automation
                {
                    job.stop();
                    self.pending.push_back(config);
                }
                continue;
            }
            collection.loading = false;
            self.pending.push_back(config);
        }
    }

    fn next_source(&mut self, primary_busy: bool) -> Option<Config> {
        if primary_busy || self.loading() {
            return None;
        }
        if let Some(config) = self.pending.pop_front() {
            return Some(config);
        }
        // Let the rest of the scheduled sources finish before retrying a failed one.
        let now = Instant::now();
        let (key, collection) = self
            .collections
            .iter_mut()
            .filter(|(_, c)| c.retry_at.is_some_and(|at| at <= now))
            .min_by_key(|(_, c)| c.retry_at)?;
        collection.retry_at = None;
        self.configs
            .iter()
            .find(|c| c.indexed() && c.key() == *key)
            .cloned()
    }

    pub fn next_retry(&self) -> Option<Instant> {
        self.collections.values().filter_map(|c| c.retry_at).min()
    }

    pub fn loading(&self) -> bool {
        self.collections.values().any(|c| c.loading)
    }

    pub fn available(&self, track: &Track) -> bool {
        match &track.source {
            TrackSource::Remote(key, _) => self.collections.contains_key(key),
            _ => track
                .source_id
                .as_ref()
                .is_none_or(|key| self.collections.contains_key(key)),
        }
    }

    pub(super) fn active_configs(&self) -> impl Iterator<Item = &Config> {
        self.configs.iter().filter(|c| c.indexed())
    }

    pub fn validate(&self) -> Result<()> {
        let mut keys = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for config in &self.draft {
            config.validate()?;
            if config.enabled && config.kind == Kind::Folder {
                config.automation.validate()?;
            }
            if !keys.insert(config.key()) || !names.insert(config.name.trim().to_lowercase()) {
                return Err(tr(
                    "Chaque source doit avoir un nom et un compte ou une adresse distincts.",
                )
                .into());
            }
        }
        Ok(())
    }

    pub fn emby_servers(&self) -> impl Iterator<Item = (&Config, super::Server)> {
        self.active_configs().filter_map(|c| Some((c, c.server()?)))
    }

    pub fn library_config(&self, account: Option<&str>) -> Option<&Config> {
        let account = account?;
        self.emby_servers()
            .find(|(_, server)| server.account_key() == account)
            .map(|(c, _)| c)
    }

    pub fn release_library(&mut self, account: Option<&str>) {
        if let Some(key) = self.library_config(account).map(Config::key)
            && let Some(collection) = self.collections.get_mut(&key)
        {
            collection.loading = false;
        }
    }

    pub fn clear_library_error(&mut self, account: Option<&str>) {
        if let Some(key) = self.library_config(account).map(Config::key)
            && let Some(collection) = self.collections.get_mut(&key)
        {
            collection.error = None;
        }
    }

    pub fn library_error(&mut self, account: Option<&str>, error: String) {
        if let Some(c) = self.library_config(account) {
            self.received(self.generation, c.key(), Err(error));
        }
    }

    pub fn playlists(&mut self, version: u64, key: &str, playlists: Vec<ServerPlaylist>) {
        if version == self.generation
            && let Some(collection) = self.collections.get_mut(key)
        {
            collection.playlists = playlists;
            self.dirty = true;
        }
    }

    pub fn install_library(
        &mut self,
        account: Option<&str>,
        catalog: std::sync::Arc<super::Catalog>,
    ) {
        let Some(config) = self.library_config(account) else {
            return;
        };
        let key = config.key();
        let account = account.map(str::to_owned);
        self.playlists(self.generation, &key, server_playlists(&catalog));
        let rows = emby_rows(&key, &catalog.tracks);
        if let Some(cache) = self.cache.clone() {
            let key = key.clone();
            std::thread::spawn(move || {
                if let Err(e) = store_rows(
                    &cache,
                    &key,
                    &emby_rows(&key, &catalog.tracks),
                    account.as_deref(),
                ) {
                    eprintln!("Cache des sources · {e}");
                }
            });
        }
        self.received(self.generation, key, Ok(rows));
    }

    pub fn cached(&mut self, version: u64, key: &str, rows: Vec<Entry>) {
        if self.generation == version
            && let Some(c) = self.collections.get_mut(key)
            && c.loading
            && c.rows.is_empty()
        {
            c.rows = rows;
            self.dirty = true;
        }
    }

    pub fn received(
        &mut self,
        generation: u64,
        key: String,
        result: std::result::Result<Vec<Entry>, String>,
    ) {
        if generation != self.generation {
            return;
        }
        if let Some(collection) = self.collections.get_mut(&key) {
            collection.loading = false;
            match result {
                Ok(rows) => {
                    collection.rows = rows;
                    collection.error = None;
                }
                Err(e) => collection.error = Some(e),
            }
            self.dirty = true;
        }
    }

    pub fn received_remote(
        &mut self,
        generation: u64,
        key: String,
        result: std::result::Result<Vec<Entry>, SyncFailure>,
    ) {
        if generation == self.generation
            && let Some(collection) = self.collections.get_mut(&key)
        {
            collection.retry_at = result.as_ref().err().and_then(|failure| failure.retry_at);
            self.received(generation, key, result.map_err(|failure| failure.message));
        }
    }

    fn update_mix(&mut self, change: impl FnOnce(&mut Mixes)) -> Result<()> {
        if self.mix_error.is_some() {
            return Err(tr("Playlists indisponibles.").into());
        }
        let mut updated = self.mixes.clone();
        change(&mut updated);
        preferences::save_json(&preferences::config_file("mixes.json")?, &updated, false)?;
        self.mixes = updated;
        self.dirty = true;
        Ok(())
    }
}

impl Desktop {
    pub(super) fn refresh_sources(&mut self, ctx: &Context) {
        self.reconcile_library(ctx);

        self.sources.generation += 1;
        let configs: Vec<_> = self.sources.active_configs().cloned().collect();
        let keys: std::collections::HashSet<_> = configs.iter().map(Config::key).collect();
        let keep = |track: &Track| match &track.source {
            TrackSource::Remote(key, _) => keys.contains(key),
            _ => track
                .source_id
                .as_ref()
                .is_none_or(|key| keys.contains(key)),
        };
        self.queue.retain(keep);
        self.history.retain(keep);
        self.forward.retain(keep);
        self.program.retain(keep);
        if self.current.as_ref().is_some_and(|track| !keep(track)) {
            self.stop_playback();
            self.current = None;
            self.detail_version += 1;
            self.analysis = Default::default();
            self.cover = None;
            self.karaoke.toggle(ctx, false);
        }
        self.sources.collections.retain(|key, c| {
            let keep = keys.contains(key);
            c.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            if !keep && let Some(job) = &c.job {
                job.stop();
            }
            keep
        });
        self.sources.dirty = true;
        self.sources.schedule(
            configs,
            self.emby_account.as_deref(),
            self.connecting || self.sync_cancel.is_some(),
        );
        self.advance_sources(ctx);
    }

    pub(super) fn sync_busy(&self) -> bool {
        self.connecting
            || self.sync_cancel.is_some()
            || self.sources.loading()
            || !self.sources.pending.is_empty()
    }

    pub(super) fn sync_errors(&self) -> String {
        self.sources
            .collections
            .values()
            .filter_map(|c| {
                c.error
                    .as_ref()
                    .map(|error| format!("{} · {error}", c.name))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn sync_status(&self) -> String {
        if self.sync_cancel.is_some()
            && let Some(note) = &self.sync_note
        {
            return note.clone();
        }
        self.sources
            .collections
            .values()
            .find(|c| c.loading)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| tr("Actualiser les catalogues").into())
    }

    pub(super) fn advance_sources(&mut self, ctx: &Context) {
        if let Some(config) = self
            .sources
            .next_source(self.connecting || self.sync_cancel.is_some())
        {
            if let Some(server) = config.server()
                && self.emby_account.as_ref() == Some(&server.account_key())
            {
                if self.server.is_some() {
                    self.start_sync(ctx);
                } else {
                    self.connect(ctx);
                }
                return;
            }
            if config.kind == Kind::Folder {
                self.start_local(config, local::Mode::Scan, ctx);
                return;
            }
            let version = self.sources.generation;
            let key = config.key();
            let account = config.server().map(|s| s.account_key());
            let folders = account
                .as_ref()
                .and_then(|id| self.emby_folders.get(id).cloned());
            let collection = self.sources.collections.get_mut(&key).unwrap();
            let load_cache = collection.rows.is_empty();
            collection.loading = true;
            collection.error = None;
            collection.cancel = Default::default();
            let cancel = collection.cancel.clone();
            let cache = self.sources.cache.clone();
            let send = self.send.clone();
            let repaint = ctx.clone();
            self.background(ctx, move || {
                let load = || -> Result<Vec<Entry>> {
                    if let Some(server) = config.server() {
                        let cache = Cache::for_server(&server)?.with_folders(folders.as_ref());
                        if let Ok(Some(catalog)) = cache.load() {
                            let _ = send.send(Message::ServerPlaylists(
                                version,
                                key.clone(),
                                server_playlists(&catalog),
                            ));
                            let _ = send.send(Message::SourceCached(
                                version,
                                key.clone(),
                                emby_rows(&key, &catalog.tracks),
                            ));
                            repaint.request_repaint();
                        }
                        let server = server.connect()?;
                        let catalog =
                            super::Catalog::fetch(&server, folders.as_ref(), &cancel, |_| {})?;
                        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            return Err(tr("Synchronisation annulée.").into());
                        }
                        cache.save(&catalog)?;
                        let _ = send.send(Message::ServerPlaylists(
                            version,
                            key.clone(),
                            server_playlists(&catalog),
                        ));
                        return Ok(emby_rows(&key, &catalog.tracks));
                    }
                    if load_cache
                        && let Some(cache) = &cache
                        && let Ok(rows) = local::cached(cache, &key)
                        && !rows.is_empty()
                    {
                        let _ = send.send(Message::SourceCached(version, key.clone(), rows));
                        repaint.request_repaint();
                    }
                    config.catalog()
                };
                let result = load().map(|mut rows| {
                    for row in &mut rows {
                        row.track.source_id = Some(key.clone());
                    }
                    if !cancel.load(std::sync::atomic::Ordering::Relaxed)
                        && let Some(cache) = &cache
                        && let Err(e) = store_rows(cache, &key, &rows, account.as_deref())
                    {
                        eprintln!("Cache des sources · {e}");
                    }
                    rows
                });
                Message::Source(version, key, result.map_err(SyncFailure::new))
            });
        }
    }
    fn start_local(&mut self, config: Config, mode: local::Mode, ctx: &Context) {
        let key = config.key();
        let collection = self.sources.collections.entry(key.clone()).or_default();
        if collection.loading || !config.enabled || config.kind != Kind::Folder {
            return;
        }
        let job = local::Job::new(config.automation.clone());
        collection.job = Some(job.clone());
        collection.error = None;
        collection.loading = true;
        collection.name = config.name.clone();
        let cache = self.sources.cache.clone();
        let root = ctx.clone();
        let send = self.send.clone();
        let version = self.sources.generation;
        let load_cache = collection.rows.is_empty() && matches!(mode, local::Mode::Scan);
        self.background(ctx, move || {
            if load_cache
                && let Some(cache) = &cache
                && let Ok(rows) = local::cached(cache, &key)
                && !rows.is_empty()
            {
                let _ = send.send(Message::SourceCached(version, key.clone(), rows));
                root.request_repaint_of(eframe::egui::ViewportId::ROOT);
            }
            let result = cache
                .ok_or_else(|| Box::<dyn std::error::Error>::from(tr("Cache indisponible.")))
                .and_then(|cache| {
                    local::run_with_preview(&cache, &config, mode, &job, |rows| {
                        let _ = send.send(Message::LocalIndexed(key.clone(), job.clone(), rows));
                        root.request_repaint_of(eframe::egui::ViewportId::ROOT);
                    })
                })
                .map_err(|e| e.to_string());
            root.request_repaint_of(eframe::egui::ViewportId::ROOT);
            Message::Local(key, job, result)
        });
    }

    pub(super) fn local_indexed(&mut self, key: &str, job: &local::Job, rows: Vec<Entry>) {
        if let Some(c) = self.sources.collections.get_mut(key)
            && c.loading
            && c.job
                .as_ref()
                .is_some_and(|active| std::sync::Arc::ptr_eq(&active.cancel, &job.cancel))
        {
            c.rows = rows;
            self.sources.dirty = true;
        }
    }

    pub(super) fn finish_local(
        &mut self,
        key: String,
        job: local::Job,
        result: std::result::Result<Vec<Entry>, String>,
        ctx: &Context,
    ) {
        if !self
            .sources
            .collections
            .get(&key)
            .and_then(|c| c.job.as_ref())
            .is_some_and(|active| std::sync::Arc::ptr_eq(&active.cancel, &job.cancel))
        {
            return;
        }
        if let Ok(rows) = &result
            && let Some(track) = &mut self.current
            && matches!(track.source, TrackSource::File(_))
            && track.source_id.as_ref() == Some(&key)
            && let Some(row) = rows.iter().find(|r| r.track.source == track.source)
        {
            *track = row.track.clone();
            let track = track.clone();
            self.detail_version += 1;
            let version = self.detail_version;
            let cache = self.sources.cache.clone();
            self.background(ctx, move || {
                Message::Details(
                    version,
                    super::Details::load(&track, None, cache.as_ref(), None),
                )
            });
        }
        self.sources.received(self.sources.generation, key, result);
        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn sync_waits_for_each_source_and_continues_after_failure() {
        let mut sources = Sources::default();
        for (kind, address) in [
            (Kind::Folder, "/music"),
            (Kind::Emby, "https://music.test"),
            (Kind::Jellyfin, "https://other.test"),
            (Kind::Folder, "/disabled"),
        ] {
            sources.configs.push(Config {
                kind,
                address: address.into(),
                token: "test".into(),
                enabled: address != "/disabled",
                ..Default::default()
            });
        }
        let primary = sources.configs[1].server().unwrap().account_key();
        for connecting in [true, false] {
            sources.schedule(
                sources.active_configs().cloned().collect(),
                Some(&primary),
                connecting,
            );
            if !connecting {
                assert_eq!(sources.next_source(false).unwrap().kind, Kind::Emby);
            }
            assert!(sources.next_source(true).is_none());
            let folder = sources.next_source(false).unwrap();
            assert_eq!(folder.kind, Kind::Folder);
            sources.collections.get_mut(&folder.key()).unwrap().loading = true;
            assert!(sources.next_source(false).is_none());
            sources.received(sources.generation, folder.key(), Err("offline".into()));
            assert_eq!(sources.next_source(false).unwrap().kind, Kind::Jellyfin);
            assert!(sources.next_source(false).is_none());
        }
    }

    #[test]
    fn retries_only_the_failed_server_after_other_sources_and_keeps_cached_rows() {
        let mut sources = Sources::default();
        let config = Config {
            name: "Library".into(),
            address: "https://music.test".into(),
            ..Default::default()
        };
        let key = config.key();
        let folder = Config {
            kind: Kind::Folder,
            address: "/music".into(),
            ..Default::default()
        };
        sources.configs = vec![config, folder];
        sources.schedule(sources.configs.clone(), None, false);
        assert_eq!(sources.next_source(false).unwrap().key(), key);
        sources.collections.get_mut(&key).unwrap().loading = true;
        sources.cached(
            0,
            &key,
            vec![Entry::new(Track::local("cached".into()), "mp3", 0, 0, 0)],
        );
        let failure = SyncFailure::new(crate::source::EmbyHttpError(503).into());
        assert!(failure.retry_at.unwrap() > Instant::now());
        sources.received_remote(0, key.clone(), Err(failure));
        assert_eq!(sources.collections[&key].rows.len(), 1);
        assert!(sources.next_retry().is_some());
        sources.collections.get_mut(&key).unwrap().retry_at = Some(Instant::now());
        assert_eq!(sources.next_source(false).unwrap().kind, Kind::Folder);
        assert!(sources.next_source(true).is_none());
        assert_eq!(sources.next_source(false).unwrap().key(), key);
        assert!(sources.next_retry().is_none());
        assert!(sources.next_source(false).is_none());
        for status in [401, 403, 404] {
            let failure = SyncFailure::new(crate::source::EmbyHttpError(status).into());
            sources.received_remote(0, key.clone(), Err(failure));
            assert!(sources.next_retry().is_none());
        }
        sources.received_remote(
            1,
            key,
            Err(SyncFailure::new(crate::source::EmbyHttpError(502).into())),
        );
        assert!(
            sources.next_retry().is_none(),
            "stale result scheduled a retry"
        );
    }

    #[test]
    fn disabled_sources_keep_their_key_and_settings_but_cannot_play() {
        let mut state = Sources::default();
        let mut config:Config=serde_json::from_str(r#"{"kind":"Emby","name":"Maison","address":"https://music.test","token":"test","user":""}"#).unwrap();
        assert!(config.enabled);
        let key = config.key();
        config.enabled = false;
        state.configs =
            serde_json::from_str(&serde_json::to_string(&vec![config]).unwrap()).unwrap();
        assert_eq!(state.active_configs().count(), 0);
        assert_eq!(state.emby_servers().count(), 0);
        assert!(state.configs[0].stream("music").is_err());
        assert_eq!(state.configs[0].token, "test");
        state.configs[0].enabled = true;
        assert_eq!(state.emby_servers().count(), 1);
        assert_eq!(state.configs[0].key(), key);
        assert!(state.configs[0].stream("music").is_ok());
    }

    #[test]
    fn legacy_emby_becomes_a_removable_source_once() {
        let mut prefs: Preferences = serde_json::from_str(r#"{
            "address":"http://old.local/web/index.html#!/home","token":"old-token","user":"Jean Paul",
            "sources":[{"kind":"Emby","name":"Emby","address":"https://other.local","user":"","token":"other-token"}]
        }"#).unwrap();
        prefs.import_emby();
        assert_eq!(prefs.sources.len(), 2);
        let old = &prefs.sources[1];
        assert_eq!(old.name, "Emby 2");
        assert_eq!(old.address, "http://old.local");
        assert_eq!(old.user, "Jean Paul");
        assert_eq!(old.token, "old-token");
        assert!(old.validate().is_ok());
        let server = old.server().unwrap();
        assert_eq!(prefs.catalog_id, Some(server.account_key()));
        let serialized = serde_json::to_value(&prefs).unwrap();
        assert!(
            ["address", "user", "token"]
                .iter()
                .all(|k| serialized.get(k).is_none())
        );
        let mut reloaded: Preferences = serde_json::from_value(serialized).unwrap();
        reloaded.import_emby();
        assert_eq!(reloaded.sources.len(), 2);
        reloaded.sources.clear();
        reloaded.import_emby();
        assert!(reloaded.sources.is_empty());
        assert_eq!(reloaded.catalog_id, prefs.catalog_id);
    }

    #[test]
    fn emby_sources_isolate_equal_ids_and_keep_legacy_mixes() {
        let mut s = Sources::default();
        for host in ["one", "two"] {
            s.configs.push(Config {
                enabled: true,
                kind: Kind::Emby,
                name: host.into(),
                address: format!("https://{host}.local"),
                token: "secret".into(),
                user: String::new(),
                automation: Default::default(),
            });
        }
        let id = "shared-id";
        let account = s.configs[1].server().unwrap().account_key();
        s.mixes.insert(
            "Mix".into(),
            vec![Reference {
                collection: format!("primary:{account}"),
                source: TrackSource::Emby(id.into()),
            }],
        );
        s.migrate_mixes();
        for c in &s.configs {
            let key = c.key();
            let item = Item {
                id: id.into(),
                name: c.name.clone(),
                ..Default::default()
            };
            s.collections.insert(
                key.clone(),
                Collection {
                    rows: emby_rows(&key, &[item]),
                    ..Default::default()
                },
            );
        }
        let second = s.configs[1].key();
        s.playlists(
            0,
            &second,
            vec![ServerPlaylist {
                id: "music".into(),
                name: "Concert".into(),
                tracks: vec![id.into(), id.into()],
            }],
        );
        let catalog = s.combined(None, None);
        let playlist = &catalog.playlist_tracks[&format!("server:{second}:music")];
        assert_eq!(playlist.len(), 2);
        assert!(playlist.iter().all(|i| i.name == "two"));
        let tracks = &catalog.tracks;
        assert_eq!(tracks.len(), 2);
        assert!(Track::from(&tracks[0]).source != Track::from(&tracks[1]).source);
        assert_eq!(catalog.playlist_tracks["mix:Mix"][0].name, "two");
        s.collections.remove(&s.configs[1].key());
        assert!(s.combined(None, None).playlist_tracks["mix:Mix"].is_empty());
    }

    fn fixture(kind: Kind, replies: Vec<(&str, &str, &str)>) -> Vec<Entry> {
        fixture_result(kind, replies).unwrap()
    }

    fn fixture_result(kind: Kind, replies: Vec<(&str, &str, &str)>) -> Result<Vec<Entry>> {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let config = Config {
            enabled: true,
            kind,
            name: "Test".into(),
            address: format!("http://{}", socket.local_addr().unwrap()),
            token: "test-token".into(),
            user: String::new(),
            automation: Default::default(),
        };
        thread::scope(|scope| {
            let worker=scope.spawn(move||{
                for (path,auth,body) in replies{
                    let start=Instant::now();
                    let mut stream=loop{
                        if let Ok((stream,_))=socket.accept(){break stream;}
                        assert!(start.elapsed()<Duration::from_secs(5),"missing request {path}");
                        thread::sleep(Duration::from_millis(5));
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut headers=String::new();
                    for line in BufReader::new(&stream).lines(){
                        let line=line.unwrap();
                        if line.is_empty(){break;}
                        headers.push_str(&line);
                        headers.push('\n');
                    }
                    assert!(headers.contains(path),"{headers}");
                    assert!(headers.contains(auth),"{headers}");
                    if body.is_empty() {
                        // Simulate a connection drop before the first response byte.
                        continue;
                    }
                    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                }
            });
            let rows = config.catalog();
            worker.join().unwrap();
            let rows = rows?;
            for entry in &rows {
                let TrackSource::Remote(key, id) = &entry.track.source else {
                    panic!()
                };
                assert_eq!(key, &config.key());
                let request = config.stream(id).unwrap();
                assert!(request.url.starts_with(&config.address));
                assert!(!format!("{:?}", request.command()).contains("test-token"));
                assert!(
                    !serde_json::to_string(&entry.track)
                        .unwrap()
                        .contains("test-token")
                );
            }
            Ok(rows)
        })
    }

    #[test]
    fn an_interrupted_catalog_must_not_replace_the_cached_rows() {
        let rows = fixture_result(
            Kind::Jellyfin,
            vec![
                (
                    "StartIndex=0",
                    "test-token",
                    r#"{"TotalRecordCount":2,"Items":[{"Id":"one","Name":"Titre"}]}"#,
                ),
                ("StartIndex=1", "test-token", r#"{"Items":[]}"#),
            ],
        );
        assert!(rows.is_err());
    }

    #[test]
    fn catalogs_keep_provider_authentication_and_pagination_across_disconnects() {
        let rows = fixture(
            Kind::Jellyfin,
            vec![
                (
                    "StartIndex=0",
                    "Token=\"test-token\"",
                    r#"{"TotalRecordCount":2,"Items":[{"Id":"one","Name":"Titre","Artists":["A"],"RunTimeTicks":25000000}]}"#,
                ),
                ("StartIndex=1", "Authorization: MediaBrowser", ""),
                (
                    "StartIndex=1",
                    "Authorization: MediaBrowser",
                    r#"{"TotalRecordCount":2,"Items":[{"Id":"two","Name":"Suite"}]}"#,
                ),
            ],
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].track.duration, 2.5);
        let rows = fixture(
            Kind::Emby,
            vec![
                ("/Items?", "X-Emby-Token: test-token", ""),
                (
                    "/Items?",
                    "X-Emby-Token: test-token",
                    r#"{"Items":[{"Id":"one","Name":"Titre"}],"TotalRecordCount":1}"#,
                ),
            ],
        );
        assert_eq!(rows.len(), 1);
        let rows = fixture(
            Kind::Plex,
            vec![
                (
                    "/library/sections ",
                    "X-Plex-Token: test-token",
                    r#"{"MediaContainer":{"Directory":[{"key":"1","type":"movie"},{"key":"2","type":"artist"}]}}"#,
                ),
                (
                    "/library/sections/2/all?type=10",
                    "X-Plex-Token: test-token",
                    "",
                ),
                (
                    "/library/sections/2/all?type=10",
                    "X-Plex-Token: test-token",
                    r#"{"MediaContainer":{"totalSize":1,"Metadata":[{"grandparentTitle":"A","parentTitle":"B","title":"C","duration":12000,"Media":[{"audioCodec":"flac","Part":[{"key":"/library/parts/3/4/file.flac"}]}]}]}}"#,
                ),
            ],
        );
        assert_eq!(rows[0].track.duration, 12.);
        assert_eq!(rows[0].track.artist, "A");
        let rows = fixture(
            Kind::OpenSubsonic,
            vec![
                ("songOffset=0", "apiKey=test-token", ""),
                (
                    "songOffset=0",
                    "apiKey=test-token",
                    r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"a&b","title":"Essai","duration":90,"genre":"Rock","year":2024,"coverArt":"art-1"}]}}}"#,
                ),
                (
                    "songOffset=1",
                    "apiKey=test-token",
                    r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#,
                ),
            ],
        );
        assert_eq!(rows[0].track.duration, 90.);
        assert_eq!(rows[0].genre, "Rock");
        assert_eq!(rows[0].year, Some(2024));
        assert_eq!(rows[0].provider_art.as_ref().unwrap().id, "art-1");
        assert!(rows[0].track.cover.is_none());
    }

    #[test]
    fn provider_urls_keep_ids_and_secrets_separate() {
        let mut c = Config {
            enabled: true,
            kind: Kind::OpenSubsonic,
            name: "Music".into(),
            address: "https://music.example/sub".into(),
            user: "A & B".into(),
            token: "abc&def".into(),
            automation: Default::default(),
        };
        let r = c.stream("x&y").unwrap();
        assert!(r.url.contains("/sub/rest/stream.view?format=raw&id=x%26y"));
        assert!(r.url.contains("u=A+%26+B&p=abc%26def"));
        c.kind = Kind::Plex;
        assert!(c.stream("https://elsewhere.test/").is_err());
        assert!(c.stream("/library/parts/../other").is_err());
        c.token = "token\nHeader: value".into();
        assert!(c.stream("/library/parts/3/file.mp3").is_err());
    }

    #[test]
    fn mixed_session_preserves_provider_identity_and_order() {
        let mut tracks = Vec::new();
        for source in [
            TrackSource::Emby("one".into()),
            TrackSource::Remote("B".into(), "one".into()),
            TrackSource::File("music.flac".into()),
        ] {
            tracks.push(Track {
                source,
                ..Track::local(Default::default())
            });
        }
        let program = super::super::Program::mixed(tracks.clone(), 0, false);
        let mut restored: super::super::Program =
            serde_json::from_slice(&serde_json::to_vec(&program).unwrap()).unwrap();
        assert!(restored.mixed);
        for expected in &tracks[1..] {
            assert!(
                restored
                    .next(false, super::super::RepeatMode::default())
                    .unwrap()
                    .source
                    == expected.source
            );
        }
        assert!(!restored.can_advance(super::super::RepeatMode::default()));
    }

    #[test]
    fn library_keeps_both_editions_and_mixes_keep_order() {
        let mut state = Sources::default();
        for (key, codec) in [("A", "mp3"), ("B", "flac")] {
            let track = Track {
                title: "Clair de lune".into(),
                artist: "Debussy".into(),
                album: "Suite".into(),
                source: TrackSource::Remote(key.into(), "same-id".into()),
                ..Track::local(Default::default())
            };
            state.collections.insert(
                key.into(),
                Collection {
                    rows: vec![Entry::new(track, codec, 0, 0, 0)],
                    ..Default::default()
                },
            );
        }
        let mix = ["A", "missing", "B", "A"]
            .into_iter()
            .map(|key| Reference {
                collection: key.into(),
                source: TrackSource::Remote(key.into(), "same-id".into()),
            })
            .collect();
        state.mixes.insert("Test".into(), mix);
        state.mixes = serde_json::from_slice(&serde_json::to_vec(&state.mixes).unwrap()).unwrap();
        let catalog = state.combined(None, None);
        assert_eq!(catalog.tracks.len(), 2);
        assert_eq!(catalog.artists.len(), 1);
        assert_eq!(catalog.albums.len(), 1);
        let entries = &catalog.playlist_tracks["mix:Test"];
        assert_eq!(
            entries
                .iter()
                .map(|i| i.origin.as_ref().unwrap().0.as_str())
                .collect::<Vec<_>>(),
            ["A", "B", "A"]
        );
        assert_eq!(entries[2].playlist_item_id.as_deref(), Some("3"));
        state.received(42, "A".into(), Ok(vec![]));
        assert_eq!(state.collections["A"].rows.len(), 1);
    }
}
