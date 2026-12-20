use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::Context;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::catalog::{self, Cache, Catalog};
use super::library::{CoverKey, Item, Page, Query, Server, Track, TrackSource};
use super::mcp::{Call, ToolOutput};
use super::{Desktop, LibraryView, Message, RepeatMode, Slot, Tab};
use crate::{Result, source::valid_item_id};

const TOOLS: &[(&str, &str)] = &[
    (
        "library_search",
        "Rechercher et paginer les titres, albums, artistes ou playlists Emby. Utiliser playlist_id pour lire les entrées d’une playlist et leur PlaylistItemId.",
    ),
    (
        "library_facets",
        "Lister les genres et années de la bibliothèque.",
    ),
    (
        "library_item",
        "Lire la fiche musicale d’un titre, album, artiste ou playlist par identifiant.",
    ),
    (
        "library_cover",
        "Afficher en image la pochette du titre ou de l’album, la photo de l’artiste ou l’image de la playlist.",
    ),
    (
        "player_status",
        "Lire le titre, l’album et l’artiste en cours, la position, les infos audio et la vue affichée dans Rumby.",
    ),
    (
        "player_queue",
        "Lire la file d’attente dans l’ordre de lecture. offset permet de paginer.",
    ),
    (
        "player_play",
        "Lancer un titre, un album, un artiste ou une playlist par identifiant. Un album, artiste ou playlist devient la liste principale de lecture.",
    ),
    (
        "player_control",
        "Contrôler la lecture et la file d’attente. seek utilise des secondes, remove et move des indices de file commençant à zéro.",
    ),
    (
        "player_enqueue",
        "Ajouter les titres donnés à la fin de la file, dans l’ordre fourni.",
    ),
    (
        "player_show",
        "Afficher les titres, les grilles d’artistes et d’albums, une fiche, une playlist ou la file d’attente. query recherche dans la vue ouverte. genre et year filtrent les titres.",
    ),
    (
        "playlist_edit",
        "Créer ou modifier une playlist audio sur Emby. create utilise name et éventuellement track_ids, append utilise track_ids, remove utilise entry_ids, move utilise entry_id et index.",
    ),
    (
        "library_sync",
        "Démarrer la synchronisation en arrière-plan avec Emby.",
    ),
];

pub fn known(name: &str) -> bool {
    TOOLS.iter().any(|(tool, _)| *tool == name)
}

pub fn descriptions() -> Vec<Value> {
    let id = json!({"type":"string","minLength":1,"maxLength":64});
    let ids = json!({"type":"array","items":id,"minItems":1,"maxItems":100});
    let kind = json!({"enum":["track","album","artist","playlist"]});
    let offset = json!({"type":"integer","minimum":0});
    let limit = json!({"type":"integer","minimum":1,"maximum":200,"default":50});
    TOOLS.iter().map(|(name, description)| {
        let (properties, required) = match *name {
            "library_search" => (json!({
                "kind":kind,"query":{"type":"string","maxLength":256},"album_id":id,"artist_id":id,
                "playlist_id":id,"genre":{"type":"string","maxLength":256},"year":{"type":"integer","minimum":1,"maximum":9999},
                "offset":offset,"limit":limit
            }), json!([])),
            "library_item" | "library_cover" | "player_play" => (
                json!({"kind":kind,"id":id}), json!(["id"]),
            ),
            "player_queue" => (json!({"offset":offset,"limit":limit}), json!([])),
            "player_control" => (json!({
                "action":{"enum":["pause","resume","stop","next","previous","seek","shuffle","repeat","remove","move","clear"]},
                "seconds":{"type":"number","minimum":0},"enabled":{"type":"boolean"},"mode":{"enum":["off","all","one"]},
                "index":offset,"to_index":offset
            }), json!(["action"])),
            "player_enqueue" => (json!({"track_ids":ids}), json!(["track_ids"])),
            "player_show" => (json!({
                "view":{"enum":["library","artists","albums","artist","album","playlist","playlists","queue"]},
                "id":id,"artist_tracks":{"type":"boolean"},"query":{"type":"string","maxLength":256},
                "genre":{"type":"string","maxLength":256},"year":{"type":"integer","minimum":1,"maximum":9999}
            }), json!(["view"])),
            "playlist_edit" => (json!({
                "action":{"enum":["create","append","remove","move"]},"playlist_id":id,
                "name":{"type":"string","minLength":1,"maxLength":200},"track_ids":ids,"entry_ids":ids,"entry_id":id,"index":offset
            }), json!(["action"])),
            _ => (json!({}), json!([])),
        };
        let read_only = matches!(*name, "library_search" | "library_facets" | "library_item" | "library_cover" | "player_status" | "player_queue");
        json!({
            "name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":read_only,"destructiveHint":matches!(*name, "playlist_edit" | "player_control" | "player_play")}
        })
    }).collect()
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Track,
    Album,
    Artist,
    Playlist,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Paging {
    offset: usize,
    limit: Option<usize>,
}

impl Paging {
    fn limit(&self) -> Result<usize> {
        match self.limit {
            None => Ok(50),
            Some(n @ 1..=200) => Ok(n),
            _ => Err("limit doit être compris entre 1 et 200.".into()),
        }
    }

    fn response(&self, items: impl Iterator<Item = Value>, total: usize) -> Result<Value> {
        let items: Vec<_> = items.take(self.limit()?).collect();
        let next = self.offset.saturating_add(items.len());
        Ok(json!({"items":items,"total":total,"offset":self.offset,
            "next_offset":(!items.is_empty() && next < total).then_some(next)}))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    query: String,
    artist_id: Option<String>,
    album_id: Option<String>,
    playlist_id: Option<String>,
    genre: Option<String>,
    year: Option<u32>,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    #[serde(default)]
    kind: Kind,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum View {
    Library,
    Artists,
    Albums,
    Artist,
    Album,
    Playlist,
    Playlists,
    Queue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Show {
    view: View,
    id: Option<String>,
    #[serde(default)]
    artist_tracks: bool,
    query: Option<String>,
    genre: Option<String>,
    year: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enqueue {
    track_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaylistEdit {
    action: PlaylistAction,
    playlist_id: Option<String>,
    name: Option<String>,
    track_ids: Option<Vec<String>>,
    entry_ids: Option<Vec<String>>,
    entry_id: Option<String>,
    index: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlaylistAction {
    Create,
    Append,
    Remove,
    Move,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    action: PlayerAction,
    seconds: Option<f64>,
    enabled: Option<bool>,
    mode: Option<RepeatMode>,
    index: Option<usize>,
    to_index: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlayerAction {
    Pause,
    Resume,
    Stop,
    Next,
    Previous,
    Seek,
    Shuffle,
    Repeat,
    Remove,
    Move,
    Clear,
}

fn args<T: DeserializeOwned>(value: Value) -> Result<T> {
    Ok(serde_json::from_value(value)?)
}

fn id(value: &str) -> Result<&str> {
    if value.len() <= 64 && valid_item_id(value) {
        Ok(value)
    } else {
        Err("Identifiant Emby invalide.".into())
    }
}

fn ids(values: &[String]) -> Result<()> {
    if !(1..=100).contains(&values.len()) {
        return Err("Indiquez entre 1 et 100 identifiants.".into());
    }
    values.iter().try_for_each(|value| id(value).map(|_| ()))
}

fn required<T>(option: Option<T>, name: &str) -> Result<T> {
    option.ok_or_else(|| format!("Renseignez {name}.").into())
}

#[derive(Clone)]
struct Library {
    scoped: bool,
    catalog: Option<Arc<Catalog>>,
    cache: Option<Cache>,
    server: Option<Server>,
}

impl Library {
    fn server(&self) -> Result<&Server> {
        self.server
            .as_ref()
            .ok_or_else(|| "Emby est indisponible.".into())
    }

    fn all(&self, query: Query) -> Result<Vec<Item>> {
        if self.scoped {
            let catalog = self
                .catalog
                .as_ref()
                .ok_or("Le catalogue des dossiers sélectionnés est en cours de chargement.")?;
            return match (self.server.as_ref(), query) {
                (Some(server), Query::Playlists) => catalog.scoped_playlists(server),
                (Some(server), Query::Playlist(id)) => catalog
                    .scoped_playlist(server, id)
                    .map(Option::unwrap_or_default),
                (_, query) => Ok(catalog.view(query).items),
            };
        }
        if let Some(catalog) = &self.catalog
            && !(self.server.is_some() && matches!(query, Query::Playlist(_) | Query::Playlists))
        {
            return Ok(catalog.view(query).items);
        }
        catalog::all(self.server()?, query, &AtomicBool::new(false), |_, _| {})
    }

    fn search(&self, request: Search) -> Result<Value> {
        for value in [&request.artist_id, &request.album_id, &request.playlist_id]
            .into_iter()
            .flatten()
        {
            id(value)?;
        }
        if request.query.chars().count() > 256
            || request
                .genre
                .as_ref()
                .is_some_and(|genre| genre.chars().count() > 256)
            || request.year.is_some_and(|year| !(1..=9999).contains(&year))
        {
            return Err("Filtre de recherche invalide.".into());
        }
        let paging = Paging {
            offset: request.offset.unwrap_or_default(),
            limit: request.limit,
        };
        let limit = paging.limit()?;
        let lowered = request.query.trim().to_lowercase();
        let (query, text_filter) = if let Some(playlist_id) = request.playlist_id {
            (Query::Playlist(playlist_id), lowered)
        } else {
            match request.kind {
                Kind::Track => (
                    Query::Tracks {
                        artist: request.artist_id,
                        album: request.album_id,
                        search: lowered,
                        genre: request.genre,
                        year: request.year,
                        quality: None,
                    },
                    String::new(),
                ),
                Kind::Artist => (Query::Artists, lowered),
                Kind::Album => (Query::Albums(request.artist_id), lowered),
                Kind::Playlist => (Query::Playlists, lowered),
            }
        };
        let live_playlists =
            self.server.is_some() && matches!(query, Query::Playlist(_) | Query::Playlists);
        if let Some(catalog) = &self.catalog
            && !live_playlists
        {
            return page_items(paging, catalog.query(query).into_iter(), &text_filter);
        }
        if !self.scoped && text_filter.is_empty() && !matches!(query, Query::Playlists) {
            let Page {
                items,
                total_record_count,
            } = self
                .server()?
                .page_with_limit(query, paging.offset, limit, true)?;
            let total = total_record_count.unwrap_or(paging.offset.saturating_add(items.len()));
            return paging.response(items.iter().take(limit).map(item_data), total);
        }
        let items = self.all(query)?;
        page_items(paging, items.iter(), &text_filter)
    }

    fn item(&self, kind: Kind, value: &str) -> Result<Item> {
        let value = id(value)?;
        if let (Kind::Playlist, Some(server)) = (kind, &self.server) {
            let playlist = server.playlist_item(value)?;
            if self.scoped {
                let catalog = self
                    .catalog
                    .as_ref()
                    .ok_or("Le catalogue des dossiers sélectionnés est en cours de chargement.")?;
                if !playlist.is_audio() || catalog.scoped_playlist(server, value.into())?.is_none()
                {
                    return Err(
                        "Cette playlist est absente du catalogue des dossiers sélectionnés.".into(),
                    );
                }
            }
            return Ok(playlist);
        }
        if let Some(catalog) = &self.catalog {
            let item = match kind {
                Kind::Track => catalog.track(value).cloned(),
                Kind::Album => catalog.album(value),
                Kind::Artist => catalog.artist(Some(value), ""),
                Kind::Playlist => catalog.playlist(value),
            };
            if let Some(item) = item {
                return Ok(item);
            }
        }
        if self.scoped {
            return Err("Cet élément est absent du catalogue des dossiers sélectionnés.".into());
        }
        let detail = self.server()?.details(value)?;
        let expected = match kind {
            Kind::Track => "Audio",
            Kind::Album => "MusicAlbum",
            Kind::Artist => "MusicArtist",
            Kind::Playlist => "Playlist",
        };
        if !detail["Type"].as_str().is_some_and(|kind| kind == expected) {
            return Err("Cet identifiant ne désigne pas un élément du type demandé.".into());
        }
        Ok(serde_json::from_value(detail)?)
    }

    fn detail(&self, request: Lookup) -> Result<Value> {
        let item = self.item(request.kind, &request.id)?;
        let cached = self
            .cache
            .as_ref()
            .and_then(|cache| cache.detail(&item.id).ok().flatten());
        let detail = cached.or_else(|| self.server.as_ref()?.details(&item.id).ok());
        let mut response = item_data(&item);
        if let (Some(detail), Some(fields)) = (detail, response.as_object_mut()) {
            for key in [
                "Overview",
                "Genres",
                "Tags",
                "People",
                "CommunityRating",
                "PremiereDate",
                "ProductionYear",
                "OfficialRating",
                "Studios",
            ] {
                if let Some(value) = detail.get(key).filter(|value| !value.is_null()) {
                    fields.insert(key.into(), value.clone());
                }
            }
        }
        Ok(response)
    }

    fn cover(&self, request: Lookup) -> Result<Vec<u8>> {
        let item = self.item(request.kind, &request.id)?;
        let key = item.cover().unwrap_or_else(|| CoverKey::new(item.id, ""));
        let fallback = self
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.cover_fallback(&key));
        let stored = self
            .cache
            .as_ref()
            .and_then(|cache| cache.cover(&key).ok().flatten());
        let is_image =
            |bytes: &[u8]| bytes.starts_with(b"\xff\xd8") || bytes.starts_with(b"\x89PNG");
        if let Some(bytes) = &stored
            && is_image(bytes)
        {
            return Ok(bytes.clone());
        }
        let bytes = catalog::cover_bytes(
            self.server()?,
            &key,
            fallback.as_ref(),
            stored.is_some_and(|bytes| bytes.is_empty()),
        )
        .filter(|bytes| is_image(bytes))
        .ok_or("Emby n’a pas de pochette pour cet élément.")?;
        if let Some(cache) = &self.cache {
            let _ = cache.store_cover(&key, &bytes);
        }
        Ok(bytes)
    }

    fn play_request(&self, request: &Lookup) -> Result<Outcome> {
        let item = self.item(request.kind, &request.id)?;
        let query = match request.kind {
            Kind::Track => return Ok(Outcome::Play(vec![Track::from(&item)], None)),
            Kind::Playlist => Query::Playlist(item.id.clone()),
            Kind::Album | Kind::Artist => Query::Tracks {
                artist: matches!(request.kind, Kind::Artist).then(|| item.id.clone()),
                album: matches!(request.kind, Kind::Album).then(|| item.id.clone()),
                search: String::new(),
                genre: None,
                year: None,
                quality: None,
            },
        };
        let tracks = self
            .all(query)?
            .iter()
            .filter(|item| item.is_audio())
            .map(Track::from)
            .collect();
        Ok(Outcome::Play(tracks, Some(Box::new((request.kind, item)))))
    }

    fn edit_playlist(&self, request: PlaylistEdit) -> Result<Outcome> {
        let server = self.server()?;
        let playlist =
            || -> Result<&str> { id(required(request.playlist_id.as_deref(), "playlist_id")?) };
        let joined = |values: &[String]| -> Result<String> {
            ids(values)?;
            Ok(values.join(","))
        };
        let tracks = |values: &[String]| -> Result<String> {
            let result = joined(values)?;
            if self.scoped {
                let catalog = self
                    .catalog
                    .as_ref()
                    .ok_or("Le catalogue des dossiers sélectionnés est en cours de chargement.")?;
                let allowed = catalog.track_ids();
                if values.iter().any(|id| !allowed.contains(id.as_str())) {
                    return Err("Un titre est absent des dossiers synchronisés.".into());
                }
            }
            Ok(result)
        };
        let (value, changed) = match request.action {
            PlaylistAction::Create => {
                let name = super::playlist_edit::playlist_name(required(
                    request.name.as_deref(),
                    "name",
                )?)?;
                let mut params = vec![("Name", name), ("MediaType", "Audio")];
                let added = request.track_ids.as_deref().map(tracks).transpose()?;
                if let Some(added) = &added {
                    params.push(("Ids", added));
                }
                let value = server.playlist_write("POST", None, &params)?;
                let changed = value["Id"].as_str().unwrap_or_default().to_owned();
                (value, changed)
            }
            PlaylistAction::Append => {
                let added = tracks(required(request.track_ids.as_deref(), "track_ids")?)?;
                let playlist = playlist()?;
                (
                    server.playlist_write("POST", Some(playlist), &[("Ids", &added)])?,
                    playlist.to_owned(),
                )
            }
            PlaylistAction::Remove => {
                let removed = joined(required(request.entry_ids.as_deref(), "entry_ids")?)?;
                let playlist = playlist()?;
                (
                    server.playlist_write("DELETE", Some(playlist), &[("EntryIds", &removed)])?,
                    playlist.to_owned(),
                )
            }
            PlaylistAction::Move => {
                let entry = id(required(request.entry_id.as_deref(), "entry_id")?)?;
                let playlist = playlist()?;
                server.playlist_move(playlist, entry, required(request.index, "index")?)?;
                (json!({"ok":true}), playlist.to_owned())
            }
        };
        Ok(Outcome::PlaylistChanged(value, changed))
    }
}

fn item_data(item: &Item) -> Value {
    json!({
        "Id":item.id,"Name":item.name,"Artist":item.artist(),"Album":item.album,"AlbumId":item.album_id,
        "ArtistItems":item.artist_items.as_ref().or(item.album_artists.as_ref()),"Genres":item.genres,
        "Year":item.year(),"Overview":item.overview,"DurationSeconds":item.run_time_ticks.map(|ticks| ticks as f64 / 10_000_000.0),
        "TrackNumber":item.index_number,"DiscNumber":item.parent_index_number,"PlaylistItemId":item.playlist_item_id,
        "HasImage":item.cover().is_some(),
    })
}

fn page_items<'a>(
    paging: Paging,
    items: impl Iterator<Item = &'a Item>,
    text: &str,
) -> Result<Value> {
    let limit = paging.limit()?;
    let mut total = 0;
    let mut selected = Vec::with_capacity(limit);
    for item in items.filter(|item| text.is_empty() || item.name.to_lowercase().contains(text)) {
        if total >= paging.offset && selected.len() < limit {
            selected.push(item_data(item));
        }
        total += 1;
    }
    paging.response(selected.into_iter(), total)
}

fn track_data(track: &Track) -> Value {
    let id = match &track.source {
        TrackSource::Emby(id) => Some(id),
        TrackSource::File(_) | TrackSource::Remote(..) => None,
    };
    json!({"id":id,"title":track.title,"artist":track.artist,"artist_id":track.artist_id,
        "album":track.album,"album_id":track.album_id,"playlist_item_id":track.playlist_item_id,
        "duration_seconds":track.duration})
}

enum Outcome {
    Output(ToolOutput),
    PlaylistChanged(Value, String),
    Play(Vec<Track>, Option<Box<(Kind, Item)>>),
    Enqueue(Vec<Track>),
    Show(Box<(Show, Option<Item>)>),
}

pub struct Completed {
    call: Call,
    library: Library,
    outcome: std::result::Result<Outcome, String>,
}

impl Desktop {
    pub fn handle_mcp(&mut self, call: Call, ctx: &Context) {
        if !call.active.load(Ordering::Acquire) || call.reply.is_closed() {
            return;
        }
        let immediate = (|| -> Result<Option<Value>> {
            Ok(Some(match call.name.as_str() {
                "player_status" => {
                    let _: Empty = args(call.arguments.clone())?;
                    self.mcp_status()
                }
                "player_queue" => {
                    if self.awaiting_scoped_catalog() {
                        return Err(
                            "Le catalogue des dossiers sélectionnés est en cours de chargement."
                                .into(),
                        );
                    }
                    let paging: Paging = args(call.arguments.clone())?;
                    paging.response(
                        self.queue.iter().skip(paging.offset).map(track_data),
                        self.queue.len(),
                    )?
                }
                "player_control" => {
                    self.mcp_control(args(call.arguments.clone())?, ctx)?;
                    self.mcp_status()
                }
                "library_sync" => {
                    let _: Empty = args(call.arguments.clone())?;
                    if self.server.is_none() || self.cache.is_none() {
                        return Err(
                            "Connectez Rumby à Emby pour synchroniser la bibliothèque.".into()
                        );
                    }
                    self.start_sync(ctx);
                    json!({"syncing":self.sync_cancel.is_some()})
                }
                _ => return Ok(None),
            }))
        })();
        match immediate {
            Ok(Some(value)) => {
                let _ = call.reply.send(Ok(ToolOutput::Data(value)));
            }
            Err(error) => {
                let _ = call.reply.send(Err(error.to_string()));
            }
            Ok(None) => {
                let library = Library {
                    scoped: self.active_folders().is_some(),
                    catalog: self.catalog.clone(),
                    cache: self.cache.clone(),
                    server: self.server.clone(),
                };
                self.background(ctx, move || {
                    let outcome = run(&library, &call).map_err(|err| err.to_string());
                    Message::McpCompleted(Box::new(Completed {
                        call,
                        library,
                        outcome,
                    }))
                });
            }
        }
    }

    pub fn finish_mcp(&mut self, completed: Completed, ctx: &Context) {
        let Completed {
            call,
            library,
            outcome,
        } = completed;
        let same_server = self.cache == library.cache
            && match (&self.server, &library.server) {
                (Some(now), Some(then)) => {
                    now.user == then.user
                        && now.emby.base == then.emby.base
                        && now.emby.token == then.emby.token
                }
                (None, None) => self.cache == library.cache,
                _ => false,
            };
        if same_server && let Ok(Outcome::PlaylistChanged(_, playlist_id)) = &outcome {
            self.playlist_changed(playlist_id, ctx);
        }
        if !call.active.load(Ordering::Acquire) || call.reply.is_closed() {
            return;
        }
        let result = if same_server {
            outcome.and_then(|result| self.apply_mcp(result, ctx).map_err(|err| err.to_string()))
        } else {
            Err("Le serveur Emby a changé pendant la requête.".into())
        };
        let _ = call.reply.send(result);
    }

    fn apply_mcp(&mut self, outcome: Outcome, ctx: &Context) -> Result<ToolOutput> {
        let value = match outcome {
            Outcome::Output(output) => return Ok(output),
            Outcome::PlaylistChanged(value, _) => value,
            Outcome::Play(mut tracks, group) => {
                if self.server.is_none() {
                    return Err("Emby est indisponible pour la lecture.".into());
                }
                if tracks.is_empty() {
                    return Err("Aucun titre audio à lire.".into());
                }
                if let Some(group) = group {
                    let (kind, item) = *group;
                    if matches!(kind, Kind::Playlist) {
                        self.playlist_filters = Default::default();
                        self.playlist_search_input.clear();
                        self.playlist_filters_changed();
                    }
                    self.show_mcp_group(kind, item, true, ctx);
                    self.play_program(tracks, None, ctx);
                } else {
                    if self.program.independent_of_emby() {
                        self.program = Default::default();
                    }
                    self.play_direct(tracks.remove(0), ctx);
                }
                if let Some(error) = &self.error {
                    return Err(error.clone().into());
                }
                self.mcp_status()
            }
            Outcome::Enqueue(tracks) => {
                self.queue.extend(tracks);
                json!({"queue_length":self.queue.len()})
            }
            Outcome::Show(view) => {
                let (show, item) = *view;
                match show.view {
                    View::Library => {
                        self.show_library_view(LibraryView::Tracks, ctx);
                        self.artist = None;
                        self.album = None;
                        self.artist_tracks = false;
                        self.selection.clear();
                        self.search = show.query.unwrap_or_default().trim().to_owned();
                        self.search_input = self.search.clone();
                        self.genre = show.genre;
                        self.year = show.year;
                        self.quality = None;
                        self.load(Slot::Albums, true, ctx);
                        self.load(Slot::Tracks, true, ctx);
                    }
                    View::Artists | View::Albums => {
                        let query = show.query.unwrap_or_default().trim().to_owned();
                        if matches!(show.view, View::Artists) {
                            self.show_library_view(LibraryView::Artists, ctx);
                            self.artist_search = query;
                        } else {
                            self.show_library_view(LibraryView::Albums, ctx);
                            self.album_search = query;
                        }
                    }
                    View::Artist | View::Album | View::Playlist => {
                        let kind = match show.view {
                            View::Artist => Kind::Artist,
                            View::Album => Kind::Album,
                            _ => Kind::Playlist,
                        };
                        self.show_mcp_group(kind, item.unwrap(), show.artist_tracks, ctx);
                    }
                    View::Playlists => {
                        self.show_tab(Tab::Playlists);
                        self.playlist = None;
                        self.pending_playlist = None;
                        self.load(Slot::Playlists, true, ctx);
                    }
                    View::Queue => self.show_tab(Tab::Queue),
                }
                self.mcp_status()
            }
        };
        Ok(ToolOutput::Data(value))
    }

    fn show_mcp_group(&mut self, kind: Kind, item: Item, artist_tracks: bool, ctx: &Context) {
        match kind {
            Kind::Artist => {
                self.genre = None;
                self.year = None;
                self.quality = None;
                self.select_artist(Some(item), ctx);
                self.artist_tracks = artist_tracks;
            }
            Kind::Album => {
                self.genre = None;
                self.year = None;
                self.quality = None;
                self.artist = None;
                self.load(Slot::Albums, true, ctx);
                self.select_album(Some(item), ctx);
            }
            Kind::Playlist => {
                self.show_tab(Tab::Playlists);
                self.load(Slot::Playlists, true, ctx);
                self.choose_playlist(item, false, ctx);
            }
            Kind::Track => unreachable!(),
        }
    }

    fn mcp_control(&mut self, control: Control, ctx: &Context) -> Result<()> {
        match control.action {
            PlayerAction::Pause if self.playback.running() => self.toggle_playback(ctx),
            PlayerAction::Resume if !self.playback.running() => self.toggle_playback(ctx),
            PlayerAction::Pause | PlayerAction::Resume => {}
            PlayerAction::Stop => self.stop_playback(),
            PlayerAction::Next => self.next(ctx),
            PlayerAction::Previous => self.previous(ctx),
            PlayerAction::Seek => {
                let seconds = required(
                    control
                        .seconds
                        .filter(|value| *value >= 0.0 && value.is_finite()),
                    "seconds",
                )?;
                if self.current.is_none() {
                    return Err("Aucun titre en cours.".into());
                }
                let duration = self.playback.duration;
                self.seek(if duration > 0.0 {
                    seconds.min(duration)
                } else {
                    seconds
                });
            }
            PlayerAction::Shuffle => self.set_shuffle(required(control.enabled, "enabled")?),
            PlayerAction::Repeat => self.set_repeat(required(control.mode, "mode")?),
            PlayerAction::Remove | PlayerAction::Move => {
                let index = required(control.index, "index")?;
                let target = if matches!(control.action, PlayerAction::Move) {
                    Some(required(control.to_index, "to_index")?)
                } else {
                    None
                };
                if index >= self.queue.len()
                    || target.is_some_and(|target| target >= self.queue.len())
                {
                    return Err("Indice hors de la file d’attente.".into());
                }
                let track = self.queue.remove(index).unwrap();
                if let Some(target) = target {
                    self.queue.insert(target, track);
                }
                self.clear_queue_selection();
            }
            PlayerAction::Clear => self.clear_queue()?,
        }
        Ok(())
    }

    fn mcp_status(&self) -> Value {
        let state = if self.playback.paused {
            "paused"
        } else if self.playback.playing() {
            "playing"
        } else if self.playback.running() {
            "starting"
        } else {
            "stopped"
        };
        let tab = match self.tab {
            Tab::Library => "library",
            Tab::Playlists => "playlists",
            Tab::Queue => "queue",
        };
        let search = match (self.tab, self.library_view) {
            (Tab::Playlists, _) => &self.playlist_filters.search,
            (Tab::Library, LibraryView::Artists) => &self.artist_search,
            (Tab::Library, LibraryView::Albums) => &self.album_search,
            _ => &self.search,
        };
        let technical = self.playback.technical.as_ref().map(|t| json!({
            "codec":t.codec,"container":t.container,"sample_rate_hz":t.rate,"channels":t.channels,
            "bit_depth":t.bits,"bitrate_bps":t.bitrate,"bpm":t.bpm
        }));
        json!({
            "state":state,"track":self.current.as_ref().map(track_data),"position_seconds":self.playback.position(),
            "duration_seconds":self.playback.duration,"technical":technical,"error":self.error,
            "shuffle":self.playback_modes.shuffle,"repeat":self.playback_modes.repeat,"queue_length":self.queue.len(),
            "view":{"tab":tab,"library_view":(self.tab == Tab::Library).then_some(self.library_view),"artist_tracks":self.tab == Tab::Library && self.artist_tracks,
                "artist":self.artist.as_ref().filter(|_| self.tab == Tab::Library).map(item_data),
                "album":self.album.as_ref().filter(|_| self.tab == Tab::Library).map(item_data),
                "playlist":self.playlist.as_ref().filter(|_| self.tab == Tab::Playlists).map(item_data),
                "search":search,
                "genre":if self.tab == Tab::Playlists { &self.playlist_filters.genre } else { &self.genre },
                "year":if self.tab == Tab::Playlists { self.playlist_filters.year } else { self.year },
                "playlist_artist":(self.tab == Tab::Playlists).then_some(self.playlist_filters.artist.as_deref()).flatten(),
                "playlist_album":(self.tab == Tab::Playlists).then_some(self.playlist_filters.album.as_deref()).flatten()},
            "catalog_ready":self.catalog.is_some(),"emby_connected":self.server.is_some(),
            "syncing":self.sync_cancel.is_some()
        })
    }
}

fn run(library: &Library, call: &Call) -> Result<Outcome> {
    if !call.active.load(Ordering::Acquire) || call.reply.is_closed() {
        return Err("Requête MCP annulée.".into());
    }
    let arguments = call.arguments.clone();
    let result = match call.name.as_str() {
        "library_search" => library.search(args(arguments)?)?,
        "library_facets" => {
            let _: Empty = args(arguments)?;
            let catalog = library
                .catalog
                .as_ref()
                .ok_or("Le catalogue local est encore en chargement.")?;
            let (genres, years) = catalog.facets();
            json!({"genres":genres,"years":years})
        }
        "library_item" => library.detail(args(arguments)?)?,
        "library_cover" => {
            return Ok(Outcome::Output(ToolOutput::Cover(
                library.cover(args(arguments)?)?,
            )));
        }
        "player_play" => {
            let request: Lookup = args(arguments)?;
            return library.play_request(&request);
        }
        "player_enqueue" => {
            let request: Enqueue = args(arguments)?;
            ids(&request.track_ids)?;
            let tracks = request
                .track_ids
                .iter()
                .map(|track_id| {
                    library
                        .item(Kind::Track, track_id)
                        .map(|item| Track::from(&item))
                })
                .collect::<Result<Vec<_>>>()?;
            return Ok(Outcome::Enqueue(tracks));
        }
        "player_show" => {
            let request: Show = args(arguments)?;
            let kind = match request.view {
                View::Artist => Some(Kind::Artist),
                View::Album => Some(Kind::Album),
                View::Playlist => Some(Kind::Playlist),
                _ => None,
            };
            let item = kind
                .map(|kind| library.item(kind, required(request.id.as_deref(), "id")?))
                .transpose()?;
            if request
                .query
                .as_ref()
                .is_some_and(|query| query.chars().count() > 256)
                || request
                    .genre
                    .as_ref()
                    .is_some_and(|genre| genre.chars().count() > 256)
                || request.year.is_some_and(|year| !(1..=9999).contains(&year))
            {
                return Err("Filtre de recherche invalide.".into());
            }
            return Ok(Outcome::Show(Box::new((request, item))));
        }
        "playlist_edit" => return library.edit_playlist(args(arguments)?),
        _ => return Err("Outil inconnu.".into()),
    };
    Ok(Outcome::Output(ToolOutput::Data(result)))
}
