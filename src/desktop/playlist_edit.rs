use crate::desktop::i18n::{msg, tr};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use eframe::egui::Context;

use super::catalog::{self, Catalog};
use super::library::{Item, Query, Server, Track, TrackSource};
use super::{Desktop, Message, Slot, Tab};
use crate::{Result, source::valid_item_id};

pub(super) enum Media {
    Track(Box<Track>),
    Artist(String),
    Album(String),
    Playlist(String),
    Many(Vec<Self>),
}

impl Media {
    fn tracks(self, catalog: Option<&Catalog>) -> Result<Vec<Track>> {
        let (artist, album) = match self {
            Self::Track(track) => return Ok(vec![*track]),
            Self::Many(items) => {
                let mut tracks = Vec::new();
                for item in items {
                    tracks.extend(item.tracks(catalog)?);
                }
                return Ok(tracks);
            }
            Self::Artist(id) => (Some(id), None),
            Self::Album(id) => (None, Some(id)),
            Self::Playlist(id) => {
                return Ok(audio_tracks(
                    catalog_required(catalog)?.query(Query::Playlist(id)),
                ));
            }
        };
        Ok(audio_tracks(catalog_required(catalog)?.query(
            Query::Tracks {
                artist,
                album,
                search: String::new(),
                genre: None,
                year: None,
                quality: None,
            },
        )))
    }
}

fn audio_tracks(items: Vec<&Item>) -> Vec<Track> {
    items
        .into_iter()
        .filter(|item| item.is_audio())
        .map(Track::from)
        .collect()
}

fn catalog_required(catalog: Option<&Catalog>) -> Result<&Catalog> {
    catalog.ok_or_else(|| tr("Attends la fin du chargement du catalogue Emby.").into())
}

pub(super) fn playlist_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err(tr(
            "Le nom de la playlist doit contenir entre 1 et 200 caractères imprimables.",
        )
        .into());
    }
    Ok(name)
}

pub(super) enum Action {
    Enqueue,
    Playlist(String),
    Create,
}

pub(super) enum Dialog {
    Transfer(super::playlist_file::Transfer),
    Create {
        name: String,
        tracks: Vec<String>,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete {
        id: String,
        name: String,
        file: bool,
    },
}

pub(super) enum Edit {
    Create {
        name: String,
        tracks: Vec<String>,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete(String),
    Append {
        id: String,
        tracks: Vec<String>,
    },
    Remove {
        id: String,
        entries: Vec<String>,
    },
    Move {
        id: String,
        entry: String,
        direction: i8,
    },
}

pub(super) struct Completed {
    account: Option<String>,
    edit: Edit,
    result: std::result::Result<String, String>,
}

impl Edit {
    fn playlist(&self) -> Option<&str> {
        match self {
            Self::Create { .. } => None,
            Self::Rename { id, .. }
            | Self::Delete(id)
            | Self::Append { id, .. }
            | Self::Remove { id, .. }
            | Self::Move { id, .. } => Some(id),
        }
    }

    fn run(&self, server: &Server) -> Result<String> {
        if let Self::Create { name, tracks } = self {
            let mut seen = HashSet::new();
            let unique: Vec<_> = tracks
                .iter()
                .map(String::as_str)
                .filter(|id| valid_item_id(id) && seen.insert(*id))
                .collect();
            let mut batches = unique.chunks(50);
            let first = batches.next().map(|batch| batch.join(","));
            let mut arguments = vec![("Name", playlist_name(name)?), ("MediaType", "Audio")];
            if let Some(first) = &first {
                arguments.push(("Ids", first));
            }
            let response = server.playlist_write("POST", None, &arguments)?;
            let id = response["Id"]
                .as_str()
                .filter(|id| valid_item_id(id))
                .ok_or(tr(
                    "Emby n’a pas renvoyé l’identifiant de la playlist créée.",
                ))?;
            for batch in batches {
                if let Err(error) =
                    server.playlist_write("POST", Some(id), &[("Ids", &batch.join(","))])
                {
                    return Err(msg!("Playlist créée sur Emby, mais l’ajout des titres s’est interrompu · {error}", [error]).into());
                }
            }
            return Ok(id.into());
        }
        let id = self.playlist().unwrap();
        match self {
            Self::Rename { name, .. } => server.rename_playlist(id, playlist_name(name)?)?,
            Self::Delete(_) => server.delete_playlist(id)?,
            Self::Remove { entries, .. } => {
                editable(server, id)?;
                if entries.iter().any(|entry| !valid_item_id(entry)) {
                    return Err(tr("Identifiant d’entrée de playlist invalide.").into());
                }
                for batch in entries.chunks(50) {
                    server.playlist_write("DELETE", Some(id), &[("EntryIds", &batch.join(","))])?;
                }
            }
            Self::Append { tracks, .. } => {
                editable(server, id)?;
                let entries = catalog::all(
                    server,
                    Query::Playlist(id.into()),
                    &AtomicBool::new(false),
                    |_, _| {},
                )?;
                let mut added: HashSet<&str> =
                    entries.iter().map(|item| item.id.as_str()).collect();
                let unique: Vec<_> = tracks
                    .iter()
                    .map(String::as_str)
                    .filter(|track| valid_item_id(track) && added.insert(track))
                    .collect();
                for batch in unique.chunks(50) {
                    server.playlist_write("POST", Some(id), &[("Ids", &batch.join(","))])?;
                }
            }
            Self::Move {
                entry, direction, ..
            } => {
                editable(server, id)?;
                let entries = catalog::all(
                    server,
                    Query::Playlist(id.into()),
                    &AtomicBool::new(false),
                    |_, _| {},
                )?;
                let position = entries
                    .iter()
                    .position(|item| item.playlist_item_id.as_ref() == Some(entry))
                    .ok_or(tr("Cette entrée a disparu de la playlist."))?;
                if let Some(target) = position
                    .checked_add_signed(*direction as isize)
                    .filter(|target| *target < entries.len())
                {
                    server.playlist_move(id, entry, target)?;
                }
            }
            Self::Create { .. } => unreachable!(),
        }
        Ok(id.to_owned())
    }
}

fn editable(server: &Server, id: &str) -> Result<()> {
    if !server.playlist_item(id)?.is_editable_playlist() {
        return Err(tr("Cette playlist n’est pas modifiable.").into());
    }
    Ok(())
}

impl Desktop {
    pub(super) fn apply_media_action(&mut self, media: Media, action: Action, ctx: &Context) {
        let live_entries = match &media {
            Media::Playlist(id) if super::listening::personal(id) => {
                self.personal_query(id).map(|q| {
                    q.items(self.library_catalog().map(|c| c.as_ref()))
                        .iter()
                        .map(Track::from)
                        .collect()
                })
            }
            Media::Playlist(id) if self.playlist_edits.contains_key(id) => self
                .playlist
                .as_ref()
                .filter(|playlist| {
                    &playlist.id == id && !self.listing(Slot::PlaylistTracks).loading
                })
                .map(|_| audio_tracks(self.listing(Slot::PlaylistTracks).items.iter().collect())),
            _ => None,
        };
        let tracks = match live_entries.map_or_else(
            || media.tracks(self.library_catalog().map(|c| c.as_ref())),
            Ok,
        ) {
            Ok(tracks) if !tracks.is_empty() => tracks,
            Ok(_) => {
                self.error = Some(tr("Aucun titre audio dans cette sélection.").into());
                return;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        if self.active_folders().is_some() {
            let ids = self.catalog.as_ref().map(|catalog| catalog.track_ids());
            if tracks.iter().any(|track| {
                matches!(&track.source, TrackSource::Emby(id)
                    if ids.as_ref().is_none_or(|ids| !ids.contains(id.as_str())))
            }) {
                self.error = Some(tr("Un titre est absent des dossiers synchronisés.").into());
                return;
            }
        }
        if matches!(action, Action::Enqueue) {
            self.queue.extend(tracks);
            return;
        }
        if let Action::Playlist(id) = &action
            && super::listening::personal(id)
        {
            if id == super::listening::FAVORITES {
                self.add_favorites(tracks)
            }
            return;
        }
        if let Action::Playlist(id) = &action
            && let Some(name) = id.strip_prefix("mix:")
        {
            if let Err(e) =
                self.sources
                    .add_to_mix(name.into(), tracks, self.emby_account.as_deref())
            {
                self.error = Some(e.to_string());
            }
            return;
        }
        if tracks
            .iter()
            .any(|t| !matches!(t.source, TrackSource::Emby(_)))
        {
            self.error = Some(tr("Utilise une playlist locale pour cette sélection.").into());
            return;
        }
        let tracks: Vec<_> = tracks
            .into_iter()
            .filter_map(|track| match track.source {
                TrackSource::Emby(id) => Some(id),
                TrackSource::File(_) | TrackSource::Remote(..) => None,
            })
            .collect();
        match action {
            Action::Playlist(id) => self.edit_playlist(Edit::Append { id, tracks }, ctx),
            Action::Create => self.open_playlist_dialog(
                Dialog::Create {
                    name: String::new(),
                    tracks,
                },
                ctx,
            ),
            Action::Enqueue => unreachable!(),
        }
    }

    pub(super) fn open_playlist_dialog(&mut self, dialog: Dialog, ctx: &Context) {
        self.playlist_dialog = Some(dialog);
        ctx.memory_mut(|memory| memory.request_focus(eframe::egui::Id::new("rumby-playlist-name")));
    }

    pub(super) fn edit_playlist(&mut self, edit: Edit, ctx: &Context) {
        if self.playlist_busy {
            return;
        }
        let Some(server) = self.server.clone() else {
            self.error = Some(tr("Connecte Emby pour modifier une playlist.").into());
            return;
        };
        self.playlist_busy = true;
        self.playlist_feedback = None;
        let account = self.emby_account.clone();
        self.background(ctx, move || {
            let result = edit.run(&server).map_err(|err| err.to_string());
            Message::PlaylistEdited(Completed {
                account,
                edit,
                result,
            })
        });
    }

    pub(super) fn finish_playlist_edit(&mut self, completed: Completed, ctx: &Context) {
        if self.emby_account != completed.account {
            return;
        }
        self.playlist_busy = false;
        let was_created = matches!(completed.edit, Edit::Create { .. });
        let was_deleted = matches!(completed.edit, Edit::Delete(_));
        let affected = completed
            .result
            .as_ref()
            .ok()
            .map(String::as_str)
            .or_else(|| completed.edit.playlist())
            .unwrap_or_default();
        if was_deleted
            && completed.result.is_ok()
            && self
                .playlist
                .as_ref()
                .is_some_and(|item| item.id == affected)
        {
            self.playlist = None;
            self.pending_playlist = None;
            self.selection.clear();
        }
        if was_created
            && completed.result.is_ok()
            && let Edit::Create { name, .. } = &completed.edit
        {
            self.show_tab(Tab::Playlists);
            self.choose_playlist(
                Item {
                    id: affected.into(),
                    name: name.trim().into(),
                    ..Default::default()
                },
                false,
                ctx,
            );
        }
        self.playlist_changed(affected, ctx);
        self.playlist_feedback = Some(completed.result.map(|_| {
            if was_deleted {
                tr("Playlist supprimée.").into()
            } else if was_created {
                tr("Playlist créée.").into()
            } else {
                tr("Playlist mise à jour.").into()
            }
        }));
    }

    pub(super) fn playlist_changed(&mut self, id: &str, ctx: &Context) {
        self.playlist_edits.insert(id.into(), self.sync_version);
        self.load(Slot::Playlists, true, ctx);
        if self
            .playlist
            .as_ref()
            .is_some_and(|playlist| playlist.id == id)
        {
            self.load(Slot::PlaylistTracks, true, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};
    use url::Url;

    use super::*;

    #[test]
    fn playlist_writes_preserve_metadata_and_never_delete_a_track() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let fixture = thread::spawn(move || {
            let playlist = json!({
                "Id":"list1","Name":"Avant","Type":"Playlist","MediaType":"Audio",
                "Path":"/config/data/userplaylists/Avant [playlist]/Avant.m3u",
                "CanEditItems":true,"CanDelete":true,"Overview":"À garder"
            });
            for (verb, path, reply) in [
                ("POST", "/Playlists", json!({"Id":"list1"})),
                ("GET", "/Users/test/Items/list1", playlist.clone()),
                (
                    "GET",
                    "/Playlists/list1/Items",
                    json!({
                        "Items":[{"Id":"track1","Name":"Déjà présent","PlaylistItemId":"entry1"}],
                        "TotalRecordCount":1
                    }),
                ),
                (
                    "POST",
                    "/Playlists/list1/Items",
                    json!({"ItemAddedCount":1}),
                ),
                ("GET", "/Users/test/Items/list1", playlist.clone()),
                ("DELETE", "/Playlists/list1/Items", Value::Null),
                ("GET", "/Users/test/Items/list1", playlist.clone()),
                ("POST", "/Items/list1", Value::Null),
                (
                    "GET",
                    "/Users/test/Items/track1",
                    json!({"Id":"track1","Type":"Audio"}),
                ),
                ("GET", "/Users/test/Items/list1", playlist),
                ("DELETE", "/Items/list1", Value::Null),
            ] {
                let (mut stream, _) = socket.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut input = BufReader::new(&mut stream);
                let mut request = String::new();
                input.read_line(&mut request).unwrap();
                let mut parts = request.split_whitespace();
                assert_eq!(parts.next(), Some(verb));
                let url = Url::parse(&format!("http://{addr}{}", parts.next().unwrap())).unwrap();
                assert_eq!(url.path(), path);
                let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
                let mut size = 0;
                let mut token = false;
                loop {
                    let mut line = String::new();
                    input.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some((key, value)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("Content-Length") {
                            size = value.trim().parse::<usize>().unwrap();
                        }
                        if key.eq_ignore_ascii_case("X-Emby-Token") {
                            token = value.trim() == "fixture-token";
                        }
                    }
                }
                assert!(token);
                let mut body = vec![0; size];
                input.read_exact(&mut body).unwrap();
                if verb == "POST" && path == "/Playlists" {
                    assert_eq!(params["Name"], "Mélange & jazz");
                    assert_eq!(params["Ids"], "track1");
                }
                if verb == "POST" && path == "/Playlists/list1/Items" {
                    assert_eq!(params["Ids"], "track2");
                }
                if verb == "DELETE" && path == "/Playlists/list1/Items" {
                    assert_eq!(params["EntryIds"], "entry1,entry3");
                    assert!(!params.contains_key("Ids"));
                }
                if verb == "POST" && path == "/Items/list1" {
                    let updated: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(updated["Name"], "Après \"midi\" & jazz");
                    assert_eq!(updated["Overview"], "À garder");
                }
                let (status, body) = if reply.is_null() {
                    ("204 No Content", String::new())
                } else {
                    ("200 OK", reply.to_string())
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        let server =
            Server::from_settings(&format!("http://{addr}"), "fixture-token", "test").unwrap();
        assert_eq!(
            Edit::Create {
                name: "Mélange & jazz".into(),
                tracks: vec!["track1".into(), "track1".into()]
            }
            .run(&server)
            .unwrap(),
            "list1"
        );
        assert_eq!(
            Edit::Append {
                id: "list1".into(),
                tracks: vec!["track1".into(), "track2".into(), "track2".into()],
            }
            .run(&server)
            .unwrap(),
            "list1"
        );
        assert_eq!(
            Edit::Remove {
                id: "list1".into(),
                entries: vec!["entry1".into(), "entry3".into()]
            }
            .run(&server)
            .unwrap(),
            "list1"
        );
        assert_eq!(
            Edit::Rename {
                id: "list1".into(),
                name: "Après \"midi\" & jazz".into()
            }
            .run(&server)
            .unwrap(),
            "list1"
        );
        assert!(Edit::Delete("track1".into()).run(&server).is_err());
        assert_eq!(Edit::Delete("list1".into()).run(&server).unwrap(), "list1");
        fixture.join().unwrap();
    }
}
