use super::controls::{Icon, IconButtonStyle, icon_button};
use super::playlist_edit::{Action, Media};
// Personal listening data only. Never write tags or server playlists.
use super::{Catalog, Desktop, Item, Slot, Tab, Track, TrackSource, i18n::tr, preferences};
use crate::Result;
use eframe::egui::{self, Context, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

const LIMIT: usize = 500;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Data {
    favorites: Vec<Track>,
    recent: VecDeque<Track>,
    lists: Vec<Rule>,
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Rule {
    name: String,
    artist: String,
    album: String,
    genre: String,
    favorites: bool,
    recent: bool,
}

impl Rule {
    fn matches(&self, item: &super::Item) -> bool {
        (self.artist.is_empty() || item.artist().to_lowercase().contains(&self.artist))
            && (self.album.is_empty()
                || item
                    .album
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&self.album))
            && (self.genre.is_empty()
                || item
                    .genres
                    .iter()
                    .flatten()
                    .any(|g| g.to_lowercase().contains(&self.genre)))
    }
}

pub(super) const FAVORITES: &str = "personal:favorites";
pub(super) const HISTORY: &str = "personal:history";
const SMART: &str = "personal:smart:";

pub(super) fn personal(id: &str) -> bool {
    matches!(id, FAVORITES | HISTORY) || id.starts_with(SMART)
}

#[derive(Default)]
pub(super) struct Listening {
    data: Data,
    error: Option<String>,
    editor: Option<(Option<String>, Rule)>,
    dirty: bool,
    history_changed: bool,
    recorded: Option<u64>,
}

fn playlist(id: &str, name: &str) -> Item {
    Item {
        id: id.to_owned(),
        name: name.to_owned(),
        can_delete: Some(false),
        can_edit_items: Some(false),
        ..Default::default()
    }
}

fn pin(list: &mut super::Listing, pinned: Vec<Item>) {
    list.items.retain(|i| !personal(&i.id));
    list.items.splice(0..0, pinned);
    list.total = Some(list.items.len());
}

impl Data {
    fn playlists(&self) -> Vec<Item> {
        let mut items = vec![
            playlist(FAVORITES, tr("Favoris")),
            playlist(HISTORY, tr("Historique")),
        ];
        items.extend(
            self.lists
                .iter()
                .map(|rule| playlist(&format!("{SMART}{}", rule.name), &rule.name)),
        );
        items
    }
}

// Use the same identity for an Emby track whether it comes from the current
// account or from one of the additional catalogs.
type Key = (Option<String>, TrackSource);
fn key(track: &Track) -> Key {
    (track.source_id.clone(), track.source.clone())
}
fn item_key(item: &Item, active: Option<&str>) -> Key {
    if let Some((source, id)) = &item.origin {
        return (Some(source.clone()), id.clone());
    }
    match active {
        Some(k) => (
            Some(k.into()),
            TrackSource::Remote(k.into(), item.id.clone()),
        ),
        None => (None, TrackSource::Emby(item.id.clone())),
    }
}

#[derive(Default)]
pub(super) struct PersonalQuery {
    active: Option<String>,
    entries: Vec<Track>,
    rule: Option<Rule>,
    favorites: HashSet<Key>,
    recent: HashSet<Key>,
}

impl PersonalQuery {
    pub fn items(self, catalog: Option<&Catalog>) -> Vec<Item> {
        let tracks = catalog.map_or(&[][..], |c| c.tracks.as_slice());
        let active = self.active.as_deref();
        if let Some(mut rule) = self.rule {
            for s in [&mut rule.artist, &mut rule.album, &mut rule.genre] {
                *s = s.trim().to_lowercase()
            }
            return tracks
                .iter()
                .filter(|item| {
                    if !rule.matches(item) {
                        return false;
                    }
                    if !rule.favorites && !rule.recent {
                        return true;
                    }
                    let k = item_key(item, active);
                    (!rule.favorites || self.favorites.contains(&k))
                        && (!rule.recent || self.recent.contains(&k))
                })
                .cloned()
                .collect();
        }
        // Keep duplicate history entries in listening order, with the current
        // metadata from the catalog. Directly opened files may have no catalog.
        if self.entries.is_empty() {
            return Vec::new();
        }
        let mut wanted: HashMap<_, Option<&Item>> =
            self.entries.iter().map(|t| (key(t), None)).collect();
        for item in tracks {
            if let Some(value) = wanted.get_mut(&item_key(item, active)) {
                *value = Some(item)
            }
        }
        self.entries
            .into_iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let mut item = if let Some(item) = wanted.get(&key(&t)).copied().flatten() {
                    item.clone()
                } else if matches!(t.source, TrackSource::File(_)) && t.source_id.is_none() {
                    Item {
                        id: format!("file:{i}"),
                        origin: Some((String::new(), t.source)),
                        name: t.title,
                        album: Some(t.album),
                        artists: Some(vec![t.artist]),
                        cached_cover: t.cover,
                        run_time_ticks: Some((t.duration * 10_000_000.) as u64),
                        ..Default::default()
                    }
                } else {
                    return None;
                };
                item.playlist_item_id = Some(i.to_string());
                Some(item)
            })
            .collect()
    }
}

fn same(a: &Track, b: &Track) -> bool {
    a.source == b.source && a.source_id == b.source_id
}

impl Listening {
    pub fn load() -> Self {
        match preferences::config_file("listening.json")
            .and_then(|path| preferences::load_json(&path))
        {
            Ok(data) => Self {
                data,
                ..Default::default()
            },
            Err(e) => Self {
                error: Some(e.to_string()),
                ..Default::default()
            },
        }
    }

    fn save(&mut self) -> Result<()> {
        self.dirty = true;
        self.persist()
    }
    fn persist(&self) -> Result<()> {
        if self.error.is_none() {
            preferences::save_json(
                &preferences::config_file("listening.json")?,
                &self.data,
                false,
            )?;
        }
        Ok(())
    }

    fn remember(&mut self, version: u64, track: Track) -> Result<()> {
        if self.recorded == Some(version) {
            return Ok(());
        }
        self.recorded = Some(version);
        self.data.recent.push_front(track);
        self.data.recent.truncate(LIMIT);
        self.history_changed = true;
        self.persist()
    }

    pub(super) fn close_editor(&mut self) {
        self.editor = None;
    }

    fn rule(&self, id: &str) -> Option<&Rule> {
        let name = id.strip_prefix(SMART)?;
        self.data.lists.iter().find(|r| r.name == name)
    }
}
#[derive(Debug, PartialEq)]
enum Destination {
    Favorite,
    Queue,
    Playlist(String),
}

fn destination_menu(
    ui: &mut Ui,
    items: &[Item],
    local: bool,
    server: bool,
    favorite: Option<bool>,
) -> Option<Destination> {
    ui.set_width(232.);
    ui.spacing_mut().interact_size.y = 24.;
    ui.spacing_mut().item_spacing.y = 2.;
    let mut choice = None;
    let mut checked = favorite.unwrap_or(false);
    let close = ui
        .horizontal(|ui| {
            if ui
                .add_enabled(
                    favorite.is_some(),
                    egui::Checkbox::new(&mut checked, tr("Favoris")),
                )
                .clicked()
            {
                choice = Some(Destination::Favorite);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized(
                    [24., 24.],
                    egui::Button::new(egui::RichText::new("×").size(18.)).frame(false),
                )
                .on_hover_text(tr("Fermer"))
                .clicked()
            })
            .inner
        })
        .inner;
    if close {
        ui.close();
    }
    if ui.button(tr("File d’attente")).clicked() {
        choice = Some(Destination::Queue);
    }
    let playlists: Vec<_> = items
        .iter()
        .filter(|item| {
            item.id.starts_with("mix:") || (!item.id.contains(':') && item.is_editable_playlist())
        })
        .collect();
    if playlists.is_empty() {
        if choice.is_some() {
            ui.close()
        }
        return choice;
    }
    ui.separator();
    // Only the playlist rows scroll, leaving the two frequent actions visible.
    let height = (ui.ctx().content_rect().height() - 76.).clamp(26., 260.);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    egui::ScrollArea::vertical()
        .id_salt("destinations")
        .min_scrolled_height(24.)
        .max_height(height)
        .auto_shrink([false, true])
        .show_rows(ui, 24., playlists.len(), |ui, range| {
            for index in range {
                let item = playlists[index];
                let enabled = if item.id.starts_with("mix:") {
                    local
                } else {
                    server
                };
                let response = ui
                    .push_id(&item.id, |ui| {
                        ui.add_enabled(enabled, egui::Button::new(&item.name).truncate())
                    })
                    .inner;
                if response.on_hover_text(&item.name).clicked() {
                    choice = Some(Destination::Playlist(item.id.clone()));
                }
            }
        });
    if choice.is_some() {
        ui.close()
    }
    choice
}

impl Desktop {
    // Scope native Emby IDs to the account, even if the same server later becomes secondary.
    fn personal_track(&self, track: &Track) -> Track {
        let mut t = track.clone();
        if let TrackSource::Emby(id) = &t.source
            && let Some(config) = self.sources.library_config(self.emby_account.as_deref())
        {
            let key = config.key();
            t.source = TrackSource::Remote(key.clone(), id.clone());
            t.source_id = Some(key);
        }
        t.playlist_item_id = None;
        t
    }

    pub(super) fn record_listening(&mut self) {
        if self.playback.playing()
            && self.listening.recorded != Some(self.detail_version)
            && let Some(t) = &self.current
            && let Err(e) = self
                .listening
                .remember(self.detail_version, self.personal_track(t))
        {
            self.error = Some(e.to_string());
        }
    }

    pub(super) fn playlist_button(&mut self, ui: &mut Ui) {
        let button = icon_button(
            ui,
            Icon::Playlist,
            tr("Playlists"),
            self.current.is_some(),
            false,
            IconButtonStyle::Plain,
        );
        let Some(track) = &self.current else { return };
        let align = if self.interface.mini_player {
            egui::RectAlign::LEFT
        } else {
            egui::RectAlign::TOP
        };
        let mut favorite = None;
        let choice = egui::Popup::menu(&button)
            .id(button.id.with(self.detail_version))
            .align(align)
            .width(232.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let stored = self.personal_track(track);
                favorite = self
                    .listening
                    .data
                    .favorites
                    .iter()
                    .position(|f| same(f, &stored));
                let server = matches!(track.source, TrackSource::Emby(_))
                    && self.server.is_some()
                    && !self.playlist_busy;
                let local = stored.source_id.is_some() && self.sources.mix_error.is_none();
                destination_menu(
                    ui,
                    &self.listing(Slot::Playlists).items,
                    local,
                    server,
                    self.listening.error.is_none().then_some(favorite.is_some()),
                )
            })
            .and_then(|popup| popup.inner);
        match choice {
            Some(Destination::Favorite) => {
                if let Some(i) = favorite {
                    self.listening.data.favorites.remove(i);
                    if let Err(e) = self.listening.save() {
                        self.error = Some(e.to_string())
                    }
                } else {
                    self.add_favorites(vec![track.clone()]);
                }
            }
            Some(Destination::Queue) => self.queue.push_back(track.clone()),
            Some(Destination::Playlist(id)) => self.apply_media_action(
                Media::Track(Box::new(track.clone())),
                Action::Playlist(id),
                ui.ctx(),
            ),
            None => {}
        }
    }

    pub(super) fn personal_query(&self, id: &str) -> Option<PersonalQuery> {
        if !personal(id) {
            return None;
        }
        let data = &self.listening.data;
        let active = self
            .sources
            .library_config(self.emby_account.as_deref())
            .map(|c| c.key());
        let rule = self.listening.rule(id).cloned();
        Some(PersonalQuery {
            active,
            entries: match id {
                FAVORITES => data.favorites.clone(),
                HISTORY => data.recent.iter().cloned().collect(),
                _ => Vec::new(),
            },
            favorites: if rule.as_ref().is_some_and(|r| r.favorites) {
                data.favorites.iter().map(key).collect()
            } else {
                HashSet::new()
            },
            recent: if rule.as_ref().is_some_and(|r| r.recent) {
                data.recent.iter().map(key).collect()
            } else {
                HashSet::new()
            },
            rule,
        })
    }

    pub(super) fn sync_personal_playlists(&mut self, ctx: &Context) {
        let changed = std::mem::take(&mut self.listening.dirty);
        let history = std::mem::take(&mut self.listening.history_changed);
        let list = &mut self.listings[Slot::Playlists as usize];
        if changed
            || list
                .items
                .first()
                .is_none_or(|i| i.id != FAVORITES || i.name != tr("Favoris"))
            || list
                .items
                .get(1)
                .is_none_or(|i| i.id != HISTORY || i.name != tr("Historique"))
        {
            let pinned = self.listening.data.playlists();
            if let Some(active) = &mut self.playlist
                && let Some(item) = pinned.iter().find(|i| i.id == active.id)
            {
                active.name = item.name.clone();
            }
            pin(list, pinned);
        }
        if let Some(active) = &self.playlist
            && personal(&active.id)
            && (changed
                || history
                    && (active.id == HISTORY
                        || self.listening.rule(&active.id).is_some_and(|r| r.recent)))
        {
            if self.tab == Tab::Playlists {
                self.selection.clear()
            }
            self.load(Slot::PlaylistTracks, true, ctx)
        }
    }

    pub(super) fn add_favorites(&mut self, tracks: Vec<Track>) {
        let mut seen: HashSet<_> = self.listening.data.favorites.iter().map(key).collect();
        let added: Vec<_> = tracks
            .iter()
            .map(|t| self.personal_track(t))
            .filter(|t| seen.insert(key(t)))
            .collect();
        if added.is_empty() || self.listening.error.is_some() {
            return;
        }
        self.listening.data.favorites.splice(0..0, added);
        if let Err(e) = self.listening.save() {
            self.error = Some(e.to_string())
        }
    }

    pub(super) fn remove_favorites(&mut self) {
        let remove: HashSet<_> = self
            .selection
            .indices
            .iter()
            .filter_map(|&i| {
                let item = self.listing(Slot::PlaylistTracks).items.get(i)?;
                Some(key(&self.personal_track(&Track::from(item))))
            })
            .collect();
        self.listening
            .data
            .favorites
            .retain(|t| !remove.contains(&key(t)));
        self.selection.clear();
        if let Err(e) = self.listening.save() {
            self.error = Some(e.to_string())
        }
    }

    pub(super) fn personal_controls(&mut self, ui: &mut Ui) {
        if let Some(e) = &self.listening.error {
            ui.label(e);
            return;
        }
        let id = self
            .playlist
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            if id == FAVORITES
                && !self.selection.indices.is_empty()
                && ui.button(tr("Retirer des favoris")).clicked()
            {
                self.remove_favorites()
            }
            if id == HISTORY
                && ui
                    .menu_button(tr("Effacer l’historique"), |ui| {
                        ui.button(tr("Confirmer la suppression")).clicked()
                    })
                    .inner
                    == Some(true)
            {
                self.listening.data.recent.clear();
                self.listening.history_changed = true;
                if let Err(e) = self.listening.persist() {
                    self.error = Some(e.to_string())
                }
            }
            if ui
                .button(format!("＋ {}", tr("Playlist intelligente")))
                .clicked()
            {
                self.listening.editor = Some((None, Rule::default()));
            }
            if let Some(rule) = self.listening.rule(&id).cloned()
                && ui.button(tr("Modifier les critères")).clicked()
            {
                self.listening.editor = Some((Some(rule.name.clone()), rule))
            }
        });
        let Some((original, r)) = &mut self.listening.editor else {
            return;
        };
        let mut save = false;
        let mut delete = false;
        let mut cancel = false;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, value) in [
                    (tr("Nom"), &mut r.name),
                    (tr("Artiste"), &mut r.artist),
                    (tr("Album"), &mut r.album),
                    (tr("Genre"), &mut r.genre),
                ] {
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(label)
                            .desired_width(125.),
                    )
                    .on_hover_text(label);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut r.favorites, tr("Favoris"));
                ui.checkbox(&mut r.recent, tr("Écoutés récemment"));
                let valid = !r.name.trim().is_empty()
                    && !self.listening.data.lists.iter().any(|other| {
                        other.name.trim() == r.name.trim() && Some(&other.name) != original.as_ref()
                    });
                save = ui
                    .add_enabled(valid, egui::Button::new(tr("Enregistrer")))
                    .clicked();
                cancel = ui.button(tr("Annuler")).clicked();
                if original.is_some() {
                    delete = ui
                        .menu_button(tr("Supprimer…"), |ui| {
                            ui.button(tr("Confirmer la suppression")).clicked()
                        })
                        .inner
                        == Some(true);
                }
            });
        });
        if cancel {
            self.listening.editor = None;
            return;
        }
        if !save && !delete {
            return;
        }
        let (original, mut rule) = self.listening.editor.take().unwrap();
        rule.name = rule.name.trim().to_owned();
        let entry = playlist(&format!("{SMART}{}", rule.name), &rule.name);
        let lists = &mut self.listening.data.lists;
        if let Some(index) = lists
            .iter()
            .position(|v| Some(&v.name) == original.as_ref())
        {
            if delete {
                lists.remove(index);
            } else {
                lists[index] = rule;
            }
        } else if save {
            lists.push(rule)
        }
        if let Err(e) = self.listening.save() {
            self.error = Some(e.to_string())
        }
        if delete {
            self.playlist = None;
            self.pending_playlist = None;
            self.selection.clear();
        } else {
            self.choose_playlist(entry, false, ui.ctx());
        }
        ui.ctx().request_repaint();
    }
}

#[test]
fn rules_combine_metadata_without_changing_it() {
    let item:super::Item=serde_json::from_value(serde_json::json!({"Id":"1","Name":"Title","Artists":["Ella"],"Album":"Live","Genres":["Vocal Jazz"]})).unwrap();
    let mut rule = Rule {
        artist: "ella".into(),
        genre: "jazz".into(),
        ..Default::default()
    };
    assert!(rule.matches(&item));
    rule.album = "studio".into();
    assert!(!rule.matches(&item));
}

#[test]
fn personal_lists_round_trip_without_confusing_sources() {
    let mut a = Track::local("A.flac".into());
    a.source_id = Some("music".into());
    let mut b = a.clone();
    b.source_id = Some("backup".into());
    let data = Data {
        favorites: vec![a.clone()],
        recent: VecDeque::from([b.clone(), a.clone()]),
        lists: vec![Rule {
            name: "Jazz".into(),
            genre: "jazz".into(),
            favorites: true,
            ..Default::default()
        }],
    };
    let saved = serde_json::to_vec(&data).unwrap();
    let data: Data = serde_json::from_slice(&saved).unwrap();
    assert!(same(&data.favorites[0], &a));
    assert!(!same(&data.favorites[0], &b));
    assert!(same(&data.recent[0], &b));
    assert!(data.lists[0].favorites);
}

#[test]
fn pinned_playlists_survive_empty_data_and_refreshes() {
    let mut list = super::Listing::default();
    let mut data = Data::default();
    pin(&mut list, data.playlists());
    assert_eq!(list.total, Some(2));
    assert!(
        list.items
            .iter()
            .all(|i| !i.is_editable_playlist() && i.can_delete == Some(false))
    );
    list.items.push(playlist("mix:Road", "Road"));
    list.items.push(playlist("42", "Server"));
    data.lists.push(Rule {
        name: "Jazz".into(),
        ..Default::default()
    });
    for _ in 0..2 {
        pin(&mut list, data.playlists());
    }
    assert_eq!(
        list.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        [FAVORITES, HISTORY, "personal:smart:Jazz", "mix:Road", "42"]
    );
    assert_eq!(list.total, Some(5));
}

#[test]
fn history_keeps_repeated_plays_and_unindexed_files() {
    let file = Track::local("unindexed.flac".into());
    let q = PersonalQuery {
        entries: vec![file.clone(), file.clone()],
        ..Default::default()
    };
    let items = q.items(None);
    assert_eq!(items.len(), 2);
    assert_ne!(items[0].playlist_item_id, items[1].playlist_item_id);
    assert!(items.iter().all(|i| same(&Track::from(i), &file)));
}

#[test]
fn personal_entries_follow_source_and_catalog_metadata() {
    let mut catalog = Catalog::default();
    let native = Item {
        id: "12".into(),
        name: "Live".into(),
        genres: Some(vec!["Jazz".into()]),
        ..Default::default()
    };
    let mut other = native.clone();
    other.origin = Some((
        "second".into(),
        TrackSource::Remote("second".into(), "12".into()),
    ));
    catalog.tracks = vec![other, native.clone()];
    let mut stored = Track::from(&native);
    stored.source_id = Some("first".into());
    stored.source = TrackSource::Remote("first".into(), "12".into());
    stored.title = "Old".into();
    let q = PersonalQuery {
        entries: vec![stored.clone()],
        active: Some("first".into()),
        ..Default::default()
    };
    let items = q.items(Some(&catalog));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Live");
    assert_eq!(
        Track::from(&items[0]).source,
        TrackSource::Emby("12".into())
    );
    let q = PersonalQuery {
        active: Some("first".into()),
        favorites: HashSet::from([key(&stored)]),
        rule: Some(Rule {
            genre: " JAZZ ".into(),
            favorites: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(q.items(Some(&catalog)), [native]);
    let q = PersonalQuery {
        entries: vec![stored],
        active: Some("second".into()),
        ..Default::default()
    };
    assert!(q.items(Some(&catalog)).is_empty());
}

#[test]
fn destination_menu_keeps_actions_above_editable_playlists() {
    use egui::{Pos2, RawInput, Rect, Shape};
    let ctx = Context::default();
    let mut items = Data::default().playlists();
    items.push(playlist("personal:smart:Jazz", "Jazz"));
    items.push(playlist("mix:Route", "Route"));
    items.push(playlist("server:other:1", "Read-only"));
    items.push(Item {
        id: "23".into(),
        name: "Concert".into(),
        can_manage_access: Some(true),
        ..Default::default()
    });
    items.extend((0..30).map(|i| playlist(&format!("mix:{i}"), &format!("List {i}"))));
    let frame = |events| {
        let mut response = None;
        let mut closed = false;
        let out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(425., 124.))),
                events,
                ..Default::default()
            },
            |ui| {
                let button = ui.put(
                    Rect::from_min_size(egui::pos2(385., 54.), egui::vec2(32., 32.)),
                    egui::Button::new("test"),
                );
                let popup = egui::Popup::menu(&button)
                    .open(true)
                    .align(egui::RectAlign::LEFT)
                    .width(232.)
                    .show(|ui| destination_menu(ui, &items, true, true, Some(false)))
                    .unwrap();
                response = popup.inner;
                closed = popup.response.should_close();
            },
        );
        (out, response, closed)
    };
    frame(vec![]);
    let (out, _, _) = frame(vec![]);
    let pos = |label| {
        out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t)
                if t.galley.text() == label
                    && s.clip_rect.contains(t.visual_bounding_rect().center()) =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let close = pos("×").unwrap();
    let favorite = pos(tr("Favoris")).unwrap();
    assert!(close.x > favorite.x);
    let press = |pressed| egui::Event::PointerButton {
        pos: close,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    frame(vec![egui::Event::PointerMoved(close), press(true)]);
    let (_, choice, closed) = frame(vec![press(false)]);
    assert!(closed && choice.is_none());
    let queue = pos(tr("File d’attente")).unwrap();
    let local = pos("Route").unwrap();
    let server = pos("Concert").unwrap();
    assert!(favorite.y < queue.y && queue.y < local.y && local.y < server.y && server.y < 124.);
    assert!(pos("Jazz").is_none() && pos("Read-only").is_none() && pos("List 29").is_none());
    for (pos, expected) in [
        (favorite, Destination::Favorite),
        (queue, Destination::Queue),
        (local, Destination::Playlist("mix:Route".into())),
        (server, Destination::Playlist("23".into())),
    ] {
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        assert_eq!(frame(vec![click(false)]).1, Some(expected));
    }
    frame(vec![
        egui::Event::PointerMoved(local),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -180.),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        },
    ]);
    for _ in 0..5 {
        frame(vec![]);
    }
    let scrolled = frame(vec![]).0;
    let visible = |label: &str| {
        scrolled.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.text().starts_with(label) && s.clip_rect.contains(t.visual_bounding_rect().center())))
    };
    assert!(visible("×"));
    assert!(visible(tr("Favoris")) && visible(tr("File d’attente")));
    assert!(!visible("Route") && visible("List "));
}
