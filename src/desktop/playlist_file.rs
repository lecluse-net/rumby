//! M3U exchange for the selected Emby library. Entries are matched against
//! the catalog only. Never open a path or request a URL from a playlist.
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use eframe::egui::Context;

use super::i18n::{msg, tr};
use super::playlist_edit::{Dialog, playlist_name};
use super::{Catalog, Desktop, Item, Message, Slot, Tab, dialogs, preferences};
use crate::{Result, source::valid_item_id};

const ID_TAG: &str = "#RUMBY-EMBY-ID:";
const URI: &str = "emby://audio/";
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

pub(super) struct Transfer {
    pub name: String,
    pub ids: Vec<String>,
    pub total: usize,
    pub unique: usize,
    pub import: bool,
}

impl Transfer {
    fn new(name: String, ids: Vec<String>, total: usize, import: bool) -> Self {
        let unique = ids.iter().collect::<HashSet<_>>().len();
        Self {
            name,
            ids,
            total,
            unique,
            import,
        }
    }
}

pub(super) enum Destination {
    Local,
    Emby,
}

pub(super) enum Outcome {
    Import(Transfer),
    Saved(String),
}

fn check_path(path: &Path) -> Result<()> {
    if path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("m3u") || ext.eq_ignore_ascii_case("m3u8"))
    {
        Ok(())
    } else {
        Err(tr("Choisis un fichier .m3u ou .m3u8.").into())
    }
}

fn filename(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(50)
        .collect();
    let stem = stem.trim_matches([' ', '.']);
    format!("{}.m3u", if stem.is_empty() { "Playlist" } else { stem })
}

fn emby_track(item: &Item) -> bool {
    item.origin.is_none() && item.is_audio() && valid_item_id(&item.id)
}

// Only export filesystem paths. Media URLs can contain access tokens.
fn media_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (path.starts_with('/')
        || path.starts_with(r"\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\')))
        && !path.chars().any(char::is_control)
        && !path.contains("://")
        && !path.contains('?')
}

fn encode(name: &str, items: &[Item]) -> Result<(Vec<u8>, usize)> {
    if items.len() > MAX_ENTRIES {
        return Err(tr("Playlist trop volumineuse.").into());
    }
    let clean = |s: &str| s.replace(char::is_control, " ");
    let mut data = Vec::new();
    writeln!(data, "#EXTM3U\n#PLAYLIST:{}", clean(name))?;
    let mut paths = 0;
    for item in items {
        if !emby_track(item) {
            return Err(tr("Seuls les titres du serveur Emby actif sont pris en charge.").into());
        }
        let seconds = item
            .run_time_ticks
            .map_or(-1, |ticks| (ticks / 10_000_000) as i64);
        let artist = clean(&item.artist());
        let title = clean(&item.name);
        let sep = if artist.is_empty() { "" } else { " - " };
        let path = item.path.as_deref().filter(|p| media_path(p));
        if path.is_some() {
            writeln!(data, "{ID_TAG}{}", item.id)?;
        }
        writeln!(data, "#EXTINF:{seconds},{artist}{sep}{title}")?;
        if let Some(path) = path {
            writeln!(data, "{path}")?;
            paths += 1;
        } else {
            writeln!(data, "{URI}{}", item.id)?;
        }
        if data.len() as u64 > MAX_BYTES {
            return Err(tr("Playlist trop volumineuse.").into());
        }
    }
    Ok((data, paths))
}

fn export(name: &str, items: &[Item]) -> Result<Option<Outcome>> {
    let (data, paths) = encode(name, items)?;
    let Some(path) = dialogs::save(tr("Exporter en M3U…"), &filename(name), "m3u")? else {
        return Ok(None);
    };
    check_path(&path)?;
    preferences::write_atomic(&path, |writer| {
        writer.write_all(&data)?;
        Ok(())
    })?;
    let mut note = msg!("Enregistré · {}", [], path.display());
    if paths < items.len() {
        let count = items.len() - paths;
        note.push_str(" · ");
        note.push_str(&msg!(
            "Titres sans chemin (Rumby uniquement) · {count}",
            [count]
        ));
    }
    Ok(Some(Outcome::Saved(note)))
}

fn path_key(path: &str) -> String {
    let mut key = path.replace('\\', "/");
    if key.starts_with("//") || key.as_bytes().get(1) == Some(&b':') {
        key.make_ascii_lowercase();
    }
    key
}

fn decode(data: &str, fallback: &str, catalog: &Catalog) -> Result<Transfer> {
    let mut by_id = HashMap::new();
    let mut by_path = HashMap::new();
    for item in catalog.tracks.iter().filter(|item| emby_track(item)) {
        by_id.insert(item.id.as_str(), item);
        if let Some(path) = item.path.as_deref().filter(|p| media_path(p)) {
            // Different tracks may share a file (e.g. a cue sheet).
            by_path
                .entry(path_key(path))
                .and_modify(|id| *id = None)
                .or_insert(Some(item.id.as_str()));
        }
    }
    let mut name = fallback;
    let mut pending = None;
    let mut ids = Vec::new();
    let mut total = 0;
    for line in data.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(title) = line.strip_prefix("#PLAYLIST:") {
            if let Ok(title) = playlist_name(title) {
                name = title;
            }
        } else if let Some(id) = line.strip_prefix(ID_TAG) {
            pending = by_id.get(id.trim()).copied();
        } else if !line.is_empty() && !line.starts_with('#') {
            total += 1;
            if total > MAX_ENTRIES {
                return Err(tr("Playlist trop volumineuse.").into());
            }
            let hint = pending.take();
            let id = if let Some(id) = line.strip_prefix(URI) {
                by_id.get(id).map(|item| item.id.as_str())
            } else if media_path(line) {
                let key = path_key(line);
                // A stale ID must not pick an unrelated file on a different server.
                hint.filter(|item| {
                    item.path
                        .as_deref()
                        .filter(|p| media_path(p))
                        .is_none_or(|path| path_key(path) == key)
                })
                .map(|item| item.id.as_str())
                .or_else(|| by_path.get(&key).copied().flatten())
            } else {
                None
            };
            if let Some(id) = id {
                ids.push(id.to_owned());
            }
        }
    }
    Ok(Transfer::new(name.to_owned(), ids, total, true))
}

fn import(catalog: &Catalog) -> Result<Option<Outcome>> {
    let Some(path) = dialogs::open_playlist()? else {
        return Ok(None);
    };
    check_path(&path)?;
    let mut bytes = Vec::new();
    File::open(&path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(tr("Playlist trop volumineuse.").into());
    }
    let fallback = path.file_stem().unwrap_or_default().to_string_lossy();
    Ok(Some(Outcome::Import(decode(
        std::str::from_utf8(&bytes)?,
        &fallback,
        catalog,
    )?)))
}

impl Desktop {
    pub(super) fn import_m3u(&mut self, ctx: &Context) {
        if let Some(catalog) = self.catalog.clone() {
            self.playlist_file(ctx, move || import(&catalog));
        }
    }

    pub(super) fn export_m3u(&mut self, ctx: &Context) {
        let Some(playlist) = &self.playlist else {
            return;
        };
        let items = &self.listing(Slot::PlaylistTracks).items;
        if self
            .sources
            .mix_len(&playlist.id)
            .is_some_and(|len| len != items.len())
        {
            self.playlist_feedback = Some(Err(tr(
                "Un titre est absent des dossiers synchronisés.",
            )
            .into()));
            return;
        }
        let name = playlist.name.clone();
        let items = items.clone();
        self.playlist_file(ctx, move || export(&name, &items));
    }

    fn playlist_file(
        &mut self,
        ctx: &Context,
        operation: impl FnOnce() -> Result<Option<Outcome>> + Send + 'static,
    ) {
        self.playlist_busy = true;
        self.playlist_feedback = None;
        let account = self.emby_account.clone();
        self.background(ctx, move || {
            Message::PlaylistFile(account, operation().map_err(|e| e.to_string()))
        });
    }

    pub(super) fn copy_playlist(&mut self, ctx: &Context) {
        let Some(playlist) = &self.playlist else {
            return;
        };
        let items = &self.listing(Slot::PlaylistTracks).items;
        let total = self.sources.mix_len(&playlist.id).unwrap_or(items.len());
        let ids = items
            .iter()
            .filter(|item| emby_track(item))
            .map(|item| item.id.clone())
            .collect();
        self.playlist_feedback = None;
        self.open_playlist_dialog(
            Dialog::Transfer(Transfer::new(playlist.name.clone(), ids, total, false)),
            ctx,
        );
    }

    pub(super) fn finish_playlist_file(
        &mut self,
        result: std::result::Result<Option<Outcome>, String>,
        ctx: &Context,
    ) {
        self.playlist_busy = false;
        match result {
            Ok(Some(Outcome::Import(transfer))) => {
                self.open_playlist_dialog(Dialog::Transfer(transfer), ctx)
            }
            Ok(Some(Outcome::Saved(note))) => self.playlist_feedback = Some(Ok(note)),
            Err(error) => self.playlist_feedback = Some(Err(error)),
            Ok(None) => {}
        }
    }

    pub(super) fn create_from_transfer(
        &mut self,
        transfer: Transfer,
        destination: Destination,
        ctx: &Context,
    ) {
        let name = transfer.name.trim().to_owned();
        let ids = transfer.ids;
        // The folder selection or catalog may have changed while the picker was open.
        let allowed = self.catalog.as_ref().map(|catalog| catalog.track_ids());
        if allowed.is_none_or(|allowed| ids.iter().any(|id| !allowed.contains(id.as_str()))) {
            self.playlist_feedback = Some(Err(tr(
                "Un titre est absent des dossiers synchronisés.",
            )
            .into()));
            return;
        }
        if matches!(destination, Destination::Emby) {
            self.edit_playlist(
                super::playlist_edit::Edit::Create { name, tracks: ids },
                ctx,
            );
            return;
        }
        if let Err(e) = self
            .sources
            .import_mix(&name, ids, self.emby_account.as_deref())
        {
            self.playlist_feedback = Some(Err(e.to_string()));
            return;
        }
        self.refresh_library(ctx);
        self.show_tab(Tab::Playlists);
        self.choose_playlist(
            Item {
                id: format!("mix:{name}"),
                name,
                can_delete: Some(false),
                ..Default::default()
            },
            false,
            ctx,
        );
        self.playlist_feedback = Some(Ok(tr("Playlist créée.").into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::TrackSource;

    fn song(id: &str, path: Option<&str>) -> Item {
        Item {
            id: id.into(),
            name: "Été, hiver".into(),
            artists: Some(vec!["Françoise".into()]),
            run_time_ticks: Some(123_000_000),
            path: path.map(str::to_owned),
            ..Default::default()
        }
    }

    fn catalog(tracks: Vec<Item>) -> Catalog {
        let mut catalog = Catalog::default();
        catalog.tracks = tracks;
        catalog
    }

    #[test]
    fn round_trip_preserves_name_order_and_repeated_entries() {
        let a = song("11", Some("/music/Été/01.flac"));
        let b = song("12", None);
        let (data, paths) = encode("À vélo", &[b.clone(), a.clone(), b.clone()]).unwrap();
        let data = String::from_utf8(data).unwrap();
        assert_eq!(paths, 1);
        assert!(data.starts_with("#EXTM3U\n#PLAYLIST:À vélo\n"));
        assert!(data.contains("#EXTINF:12,Françoise - Été, hiver\n"));
        assert!(data.contains("\n/music/Été/01.flac\n"));
        let imported = decode(&data, "copie", &catalog(vec![a, b])).unwrap();
        assert_eq!(imported.name, "À vélo");
        assert_eq!(imported.ids, ["12", "11", "12"]);
        assert_eq!((imported.total, imported.unique), (3, 2));
        // A PC with an older cache or restricted Emby paths can still use IDs.
        let other = catalog(vec![song("11", None), song("12", None)]);
        assert_eq!(decode(&data, "", &other).unwrap().ids, imported.ids);
    }

    #[test]
    fn accepts_plain_utf8_windows_and_unix_paths_but_never_guesses_between_files() {
        let catalog = catalog(vec![
            song("1", Some(r"D:\Music\A B.mp3")),
            song("2", Some("/music/L'été.flac")),
            song("3", Some("/music/same.flac")),
            song("4", Some("/music/same.flac")),
        ]);
        let data = "\u{feff}#EXTM3U\r\n\r\n#EXTINF:9,test\r\nd:/music/A B.mp3\r\n/music/L'été.flac\r\n/music/same.flac\r\n/missing\r\nhttps://test/stream\r\n";
        let result = decode(data, "Trajet", &catalog).unwrap();
        assert_eq!(result.ids, ["1", "2"]);
        assert_eq!(result.total, 5);
        assert_eq!(result.name, "Trajet");
    }

    #[test]
    fn a_stale_id_cannot_override_a_path_or_escape_the_catalog() {
        let catalog = catalog(vec![
            song("42", Some("/music/other.ogg")),
            song("99", Some("/music/song.ogg")),
        ]);
        let data =
            "#RUMBY-EMBY-ID:42\n/music/song.ogg\nemby://audio/123\n#RUMBY-EMBY-ID:99\n/elsewhere\n";
        let result = decode(data, "", &catalog).unwrap();
        assert_eq!(result.ids, ["99"]);
        assert_eq!(result.total, 3);
    }

    #[test]
    fn export_avoids_stream_urls_and_injected_entries() {
        let mut a = song("1", Some("https://example.test/stream?api_key=SECRET"));
        a.name = "title\r\nemby://audio/123".into();
        let b = song("2", Some("/music/bad\nline.flac"));
        let (bytes, paths) = encode("a\n#PLAYLIST:x", &[a, b]).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(paths, 0);
        assert!(!text.contains("SECRET"));
        assert!(!text.contains("\n#PLAYLIST:x"));
        assert!(!text.contains("\nemby://audio/123"));
        assert_eq!(filename("../A:B"), "_A_B.m3u");
        let mut other = song("1", None);
        other.origin = Some((
            "other".into(),
            TrackSource::Remote("other".into(), "1".into()),
        ));
        assert!(encode("Mixed", &[other.clone()]).is_err());
        assert!(
            decode("emby://audio/1", "", &catalog(vec![other]))
                .unwrap()
                .ids
                .is_empty()
        );
    }
}
