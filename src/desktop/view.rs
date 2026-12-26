use crate::desktop::i18n::{msg, tr};
use std::fmt::Display;

use eframe::egui::{
    self, Align, Button, Color32, ComboBox, Context, Frame, Label, Layout, Margin, Panel, RichText,
    ScrollArea, Stroke, TextEdit, Ui, Vec2,
};

use super::appearance::{self, palette};
use super::artwork::paint_fit;
use super::columns::{ArtistAlbumOrder, Column as TrackColumn, ColumnContext, Columns, TrackOrder};
use super::controls::{Icon, IconButtonStyle, icon_button, seek_slider};
use super::filters::{Filter, PlaylistFilters, QualityFilter};
use super::library::{Artwork, Item, Track, TrackSource};
use super::mcp_export::{Kind as McpExport, Status as McpExportStatus};
use super::playlist_edit::{Action as MediaChoice, Dialog, Edit, Media};
use super::playlist_file::{Destination, Transfer};
use super::preferences::NavigationSection;
use super::{Desktop, LibraryView, Listing, RepeatMode, SettingsPage, Slot, Tab, khz};

pub(super) const PLAYBACK_PADDING: i8 = 9;

fn filter_return<const N: usize>(
    ui: &mut Ui,
    title: &str,
    filters: [(Filter, Option<&str>); N],
) -> bool {
    if filters.iter().all(|(_, value)| value.is_none()) {
        return false;
    }
    let reset = back_button(ui, title, false).clicked();
    filter_labels(ui, filters);
    reset
}

fn filter_labels<const N: usize>(ui: &mut Ui, filters: [(Filter, Option<&str>); N]) {
    for (filter, value) in filters {
        if let Some(value) = value {
            ui.label(
                RichText::new(format!("{} · {value}", filter.label())).color(palette(ui).link),
            );
        }
    }
}

const BACK_TO_LIBRARY: &str = "Bibliothèque";
const BACK_TO_ARTIST: &str = "Artiste";
const BACK_TO_PLAYLIST: &str = "Playlist";

#[derive(Clone, Copy)]
enum LibraryPage {
    Collection(LibraryView),
    Filtered,
    Artist {
        tracks: bool,
        order: ArtistAlbumOrder,
    },
    ArtistAlbum,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LibraryNavigation {
    Library,
    Artist,
    Tab(LibraryView),
    ArtistTracks(bool),
    AlbumOrder(ArtistAlbumOrder),
}

fn library_header(ui: &mut Ui, page: LibraryPage) -> Option<LibraryNavigation> {
    if let LibraryPage::Collection(current) = page {
        let mut selected = None;
        for (view, label) in [
            (LibraryView::Tracks, tr("Titres")),
            (LibraryView::Artists, tr("Artistes")),
            (LibraryView::Albums, tr("Albums")),
        ] {
            if ui.selectable_label(current == view, label).clicked() && current != view {
                selected = Some(LibraryNavigation::Tab(view));
            }
        }
        return selected;
    }

    let compact =
        matches!(page, LibraryPage::Artist { tracks: false, .. }) && ui.available_width() < 340.0;
    let back = back_button(ui, tr(BACK_TO_LIBRARY), compact)
        .clicked()
        .then_some(LibraryNavigation::Library);
    let selected = match page {
        LibraryPage::ArtistAlbum => back_button(ui, tr(BACK_TO_ARTIST), false)
            .clicked()
            .then_some(LibraryNavigation::Artist),
        LibraryPage::Artist { tracks, mut order } => {
            let mut show_tracks = tracks;
            ui.selectable_value(&mut show_tracks, false, tr("Albums"));
            ui.selectable_value(&mut show_tracks, true, tr("Titres"));
            let mut selected =
                (show_tracks != tracks).then_some(LibraryNavigation::ArtistTracks(show_tracks));
            if !show_tracks {
                let previous = order;
                ui.label(tr("Tri"));
                ComboBox::from_id_salt("artist-album-sort")
                    .width(68.0)
                    .selected_text(order.label())
                    .show_ui(ui, |ui| {
                        for option in [ArtistAlbumOrder::Name, ArtistAlbumOrder::Year] {
                            ui.selectable_value(&mut order, option, option.label());
                        }
                    });
                if order != previous {
                    selected = Some(LibraryNavigation::AlbumOrder(order));
                }
            }
            selected
        }
        _ => None,
    };
    back.or(selected)
}

fn back_button(ui: &mut Ui, label: &str, compact: bool) -> egui::Response {
    let colors = palette(ui);
    let arrow_id = ui.id().with(("back-arrow", label));
    let arrow = egui::Atom::custom(arrow_id, Vec2::splat(14.0));
    let button = if compact {
        Button::new(arrow)
    } else {
        Button::new((arrow, RichText::new(label).strong().color(colors.on_accent)))
    };
    let result = button.fill(colors.accent).atom_ui(ui);
    if let Some(rect) = result.rect(arrow_id) {
        let rect = rect.shrink(1.0);
        ui.painter().arrow(
            rect.right_center(),
            egui::vec2(-rect.width(), 0.0),
            Stroke::new(1.6_f32, colors.on_accent),
        );
    }
    result.response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    result.response.on_hover_text(label)
}

fn filter_options<T: Clone + Display>(ui: &mut Ui, filter: Filter, values: &[T]) -> Option<T> {
    ui.menu_button(filter.label(), |ui| {
        if values.is_empty() {
            ui.label(muted(ui, tr("Aucune valeur.")));
            return None;
        }
        ScrollArea::vertical()
            .max_height(280.0)
            .show_rows(ui, NAV_ROW, values.len(), |ui, rows| {
                for value in &values[rows] {
                    if ui
                        .add_sized(
                            [180.0, NAV_ROW],
                            Button::new(value.to_string()).frame(false),
                        )
                        .clicked()
                    {
                        ui.close();
                        return Some(value.clone());
                    }
                }
                None
            })
            .inner
    })
    .inner
    .flatten()
}

pub(super) fn surface(color: Color32, margin: i8) -> Frame {
    Frame::new().fill(color).inner_margin(Margin::same(margin))
}

pub(super) fn accent(ui: &Ui, text: impl Into<String>) -> Button<'static> {
    let colors = palette(ui);
    Button::new(RichText::new(text).strong().color(colors.on_accent)).fill(colors.accent)
}

pub(super) fn direct_edit(ui: &mut Ui, edit: TextEdit<'_>, width: f32) -> egui::Response {
    let response = ui.add(edit.desired_width(width));
    if response.has_focus() {
        // Direct text keeps KDE Wayland from stalling after the first key (egui #7485).
        ui.ctx().output_mut(|output| output.ime = None);
    }
    response
}

fn transfer_dialog(
    ui: &mut Ui,
    transfer: &mut Transfer,
    server_name: Option<&str>,
    sources: &super::sources::Sources,
    connected: bool,
    cancel: &mut bool,
) -> Option<Destination> {
    let title = if transfer.import {
        tr("Importer un M3U…")
    } else {
        tr("Copier sur Emby…")
    };
    ui.label(RichText::new(title).strong());
    if let Some(name) = server_name {
        ui.label(name);
    }
    let visible = transfer.ids.len();
    let total = transfer.total;
    ui.label(msg!("{visible} sur {total} titres", [visible, total]));
    if transfer.unique != visible {
        ui.label(msg!("Titres distincts sur Emby · {}", [], transfer.unique));
    }
    direct_edit(
        ui,
        TextEdit::singleline(&mut transfer.name)
            .id(egui::Id::new("rumby-playlist-name"))
            .hint_text(tr("Nom de la playlist")),
        320.0,
    );
    let valid = visible > 0 && super::playlist_edit::playlist_name(&transfer.name).is_ok();
    let exists = transfer.import
        && sources
            .mix_len(&format!("mix:{}", transfer.name.trim()))
            .is_some();
    if visible == 0 {
        ui.label(tr("Aucun titre trouvé dans le catalogue Emby actif."));
    } else if exists {
        ui.label(tr("Cette playlist locale existe déjà."));
    }
    ui.horizontal_wrapped(|ui| {
        *cancel = ui.button(tr("Annuler")).clicked();
        if transfer.import
            && ui
                .add_enabled(
                    valid && !exists && sources.mix_error.is_none(),
                    Button::new(tr("Créer en local")),
                )
                .clicked()
        {
            return Some(Destination::Local);
        }
        ui.add_enabled(valid && connected, accent(ui, tr("Créer sur Emby")))
            .clicked()
            .then_some(Destination::Emby)
    })
    .inner
}

fn search_field(
    ui: &mut Ui,
    text: &mut String,
    id: &str,
    hint: &str,
    width: f32,
    applied: bool,
) -> (egui::Response, bool) {
    const CLEAR_WIDTH: f32 = 24.0;
    ui.allocate_ui_with_layout(
        Vec2::new(width, ui.spacing().interact_size.y),
        Layout::left_to_right(Align::Center),
        |ui| {
            const RADIUS: u8 = 4;
            ui.spacing_mut().item_spacing.x = 0.0;
            let background = ui.painter().add(egui::Shape::Noop);
            let input = direct_edit(
                ui,
                TextEdit::singleline(text)
                    .id_salt(id)
                    .hint_text(hint)
                    .frame(Frame::new().inner_margin(Margin::symmetric(4, 2))),
                (width - CLEAR_WIDTH).max(0.0),
            );
            let enabled = ui.is_enabled() && (applied || !text.is_empty());
            let (_, rect) = ui.allocate_space(Vec2::new(CLEAR_WIDTH, input.rect.height()));
            let clear = ui
                .interact(
                    rect,
                    input.id.with("clear"),
                    if enabled {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                )
                .on_hover_text(tr("Effacer la recherche"));
            clear.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    enabled,
                    tr("Effacer la recherche"),
                )
            });

            let visuals = ui.visuals();
            let bounds = input.rect.union(rect);
            ui.painter().set(
                background,
                egui::Shape::rect_filled(bounds, RADIUS, visuals.text_edit_bg_color()),
            );
            if enabled
                && (clear.hovered() || clear.has_focus() || clear.is_pointer_button_down_on())
            {
                let fill = if clear.is_pointer_button_down_on() {
                    visuals.widgets.active.bg_fill
                } else {
                    visuals.widgets.hovered.bg_fill
                };
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius {
                        ne: RADIUS,
                        se: RADIUS,
                        ..egui::CornerRadius::ZERO
                    },
                    fill,
                );
            }
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "×",
                egui::TextStyle::Button.resolve(ui.style()),
                if enabled {
                    visuals.text_color()
                } else {
                    visuals.weak_text_color()
                },
            );
            let stroke = if input.has_focus() || clear.has_focus() {
                visuals.selection.stroke
            } else {
                visuals.widgets.inactive.bg_stroke
            };
            ui.painter()
                .rect_stroke(bounds, RADIUS, stroke, egui::StrokeKind::Inside);

            let cleared = clear.clicked();
            if cleared {
                text.clear();
                input.request_focus();
            }
            (input, cleared)
        },
    )
    .inner
}

#[cfg(test)]
fn connection_field(ui: &mut Ui, edit: TextEdit<'_>) {
    direct_edit(ui, edit, 350.0);
}

fn muted(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(palette(ui).muted)
}

fn editing_text(ctx: &Context) -> bool {
    ctx.memory(|memory| memory.focused())
        .is_some_and(|id| TextEdit::load_state(ctx, id).is_some())
}

fn player_keys(ctx: &Context) -> Vec<egui::Key> {
    use egui::Key;
    let mut keys = Vec::new();
    if editing_text(ctx) || egui::Popup::is_any_open(ctx) {
        return keys;
    }
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
                && modifiers.is_none()
                && matches!(
                    key,
                    Key::Space | Key::PageUp | Key::PageDown | Key::F | Key::K
                )
            {
                if !repeat {
                    keys.push(*key);
                }
                return false;
            }
            true
        });
    });
    keys
}

fn delete_pressed(ui: &Ui) -> bool {
    ui.is_enabled()
        && !editing_text(ui.ctx())
        && ui.input_mut(|input| {
            input.modifiers.is_none() && input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
        })
}

fn table_cell(ui: &mut Ui, size: [f32; 2], text: RichText, sense: egui::Sense) -> egui::Response {
    let tooltip = text.text().to_string();
    ui.allocate_ui_with_layout(size.into(), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size.into());
        ui.add(Label::new(text).truncate().selectable(false).sense(sense))
            .on_hover_text(tooltip)
    })
    .inner
}

fn time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

pub(super) fn timeline(
    ui: &mut Ui,
    position: &mut f64,
    duration: f64,
    has_track: bool,
    peaks: &[f32],
) -> egui::Response {
    let known_duration = duration.is_finite() && duration > 0.0;
    let total = if known_duration {
        time(duration)
    } else {
        "-:--".into()
    };
    let galley = |text: String| {
        egui::WidgetText::from(text).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
    };
    let total = galley(total);
    let elapsed_width = galley(time(*position)).size().x.max(total.size().x);
    let (elapsed_rect, _) = ui.allocate_exact_size(
        Vec2::new(elapsed_width, total.size().y),
        egui::Sense::hover(),
    );
    let width = (ui.available_width() - total.size().x - ui.spacing().item_spacing.x).max(0.0);
    let seek = seek_slider(
        ui,
        width,
        position,
        duration,
        has_track && known_duration,
        peaks,
    );
    ui.place(elapsed_rect, Label::new(time(*position)).selectable(false));
    ui.add(Label::new(total).selectable(false));
    seek
}

impl Desktop {
    pub fn show(&mut self, ui: &mut Ui) {
        self.sync_personal_playlists(ui.ctx());
        let colors = palette(ui);
        let ctx = ui.ctx().clone();
        if self.settings_open || self.info_page.is_some() {
            ui.disable();
            ui.set_opacity(1.0);
        }
        if self.interface.mini_player {
            self.mini_player(ui);
            return;
        }
        // A fullscreen stage covers the player. Avoid drawing the entire
        // library and its covers underneath it, especially on UHD displays.
        if self.karaoke.open
            && !self.interface.karaoke.detached
            && self.info_page.is_none()
            && self.playlist_dialog.is_none()
            && ctx.input(|i| i.viewport().fullscreen == Some(true))
        {
            self.show_karaoke(&ctx);
            self.update_selection(&ctx);
            return;
        }
        Panel::top("toolbar")
            .resizable(false)
            .frame(surface(colors.panel, 9))
            .show_inside(ui, |ui| self.toolbar(ui, &ctx));
        Panel::bottom("playback")
            .resizable(false)
            .frame(surface(colors.panel, PLAYBACK_PADDING))
            .show_inside(ui, |ui| self.transport(ui, &ctx));
        if self.tab != Tab::Queue {
            let width = Panel::left("navigation")
                .default_size(self.interface.navigation_width.clamp(145.0, 340.0))
                .size_range(145.0..=340.0)
                .resizable(true)
                .show_separator_line(false)
                .frame(Frame::new().fill(colors.panel))
                .show_inside(ui, |ui| self.navigation(ui, &ctx))
                .response
                .rect
                .width()
                .round();
            if width != self.interface.navigation_width {
                self.interface.navigation_width = width;
                self.interface_changed(&ctx);
            }
        }
        let max_details = (ui.available_width() - 280.0).max(172.0);
        let width = Panel::right("details")
            .default_size(self.interface.details_width.clamp(172.0, max_details))
            .size_range(172.0..=max_details)
            .resizable(true)
            .frame(surface(colors.panel, 9))
            .show_inside(ui, |ui| self.details(ui, &ctx))
            .response
            .rect
            .width()
            .round();
        if width != self.interface.details_width {
            self.interface.details_width = width;
            self.interface_changed(&ctx);
        }
        egui::CentralPanel::default()
            .frame(surface(colors.background, 10))
            .show_inside(ui, |ui| self.content(ui, &ctx));

        self.show_playlist_dialog(&ctx);
        if !self.interface.karaoke.detached {
            self.show_karaoke(&ctx);
        }
        if let Some(page) = &mut self.info_page
            && page.show(&ctx, &self.app_icon)
        {
            self.info_page = None;
        }
        self.update_selection(&ctx);
    }

    fn toolbar(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.app_icon).fit_to_exact_size(Vec2::splat(34.0)));
            ui.label(RichText::new("Rumby").strong());
            ui.add_space(12.0);
            ui.spacing_mut().button_padding.x = 8.0;
            for (tab, name) in [
                (Tab::Library, tr("Bibliothèque")),
                (Tab::Playlists, tr("Playlists")),
                (Tab::Queue, tr("File d’attente")),
            ] {
                if ui
                    .add(Button::new(name).selected(self.tab == tab))
                    .clicked()
                {
                    self.show_tab(tab);
                }
            }
            if self.playback.running() && !self.playback.playing() {
                ui.add(egui::Spinner::new().size(14.0));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                super::help::buttons(ui, &mut self.info_page);
                if icon_button(
                    ui,
                    Icon::Mini,
                    tr("Mini-lecteur"),
                    true,
                    false,
                    IconButtonStyle::Plain,
                )
                .clicked()
                {
                    self.set_mini_player(ctx, true);
                }
                if ui.button(tr("Réglages")).clicked() {
                    self.open_settings(ctx);
                }
                let busy = self.sync_busy();
                let sync = ui.add_enabled(
                    !busy && self.sources.active_configs().next().is_some(),
                    Button::new(tr("Synchro")),
                );
                if sync.clicked() {
                    self.refresh_sources(ctx);
                }
                if busy {
                    let note = self.sync_status();
                    ui.add(egui::Spinner::new().size(14.0)).on_hover_text(&note);
                    sync.on_disabled_hover_text(note);
                } else {
                    sync.on_hover_text(tr("Actualiser les catalogues"));
                    let errors = self.sync_errors();
                    if !errors.is_empty() {
                        ui.colored_label(palette(ui).warning, tr("À vérifier"))
                            .on_hover_text(errors);
                    }
                }
                ui.separator();
                let grid = match (self.tab, self.library_view) {
                    (Tab::Library, LibraryView::Artists) => Some(LibraryView::Artists),
                    (Tab::Library, LibraryView::Albums) => Some(LibraryView::Albums),
                    _ => None,
                };
                let enabled = self.server.is_some()
                    || self.library_catalog().is_some()
                    || self.tab == Tab::Playlists && self.playlist.is_some();
                if grid.is_none()
                    && ui
                        .add_enabled(enabled, Button::new(tr("Rechercher")))
                        .clicked()
                {
                    self.submit_search(ctx);
                }
                let width = (ui.available_width() - 4.0).clamp(65.0, 250.0);
                let (search_input, id, hint, applied) = match grid {
                    Some(LibraryView::Artists) => (
                        &mut self.artist_search,
                        "rumby_artist_grid_search",
                        tr("Chercher un artiste…"),
                        false,
                    ),
                    Some(LibraryView::Albums) => (
                        &mut self.album_search,
                        "rumby_album_grid_search",
                        tr("Chercher un album…"),
                        false,
                    ),
                    _ if self.tab == Tab::Playlists && self.playlist.is_some() => (
                        &mut self.playlist_search_input,
                        "rumby_playlist_search",
                        tr("Chercher dans la playlist…"),
                        !self.playlist_filters.search.is_empty(),
                    ),
                    _ => (
                        &mut self.search_input,
                        "rumby_search",
                        tr("Titre, artiste ou album…"),
                        !self.search.is_empty(),
                    ),
                };
                let (input, cleared) = ui
                    .add_enabled_ui(enabled, |ui| {
                        search_field(ui, search_input, id, hint, width, applied)
                    })
                    .inner;
                if grid.is_none() {
                    if cleared {
                        self.clear_applied_search(ctx);
                    } else if input.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        self.submit_search(ctx);
                    }
                }
            });
        });
    }

    fn clear_applied_search(&mut self, ctx: &Context) {
        if self.tab == Tab::Playlists && self.playlist.is_some() {
            self.playlist_filters.search.clear();
            self.playlist_filters_changed();
        } else if !self.search.is_empty() {
            self.search.clear();
            if self.tab == Tab::Library {
                self.selection.clear();
            }
            self.load(Slot::Tracks, true, ctx);
        }
    }

    fn submit_search(&mut self, ctx: &Context) {
        if self.tab == Tab::Playlists && self.playlist.is_some() {
            self.playlist_filters.search = self.playlist_search_input.trim().to_owned();
            self.playlist_filters_changed();
            return;
        }
        self.search = self.search_input.trim().to_string();
        self.show_library_view(LibraryView::Tracks, ctx);
        self.selection.clear();
        if !self.search.is_empty() {
            self.artist = None;
            self.album = None;
            self.load(Slot::Albums, true, ctx);
        }
        self.load(Slot::Tracks, true, ctx);
    }

    fn navigation(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.tab == Tab::Playlists {
            ui.label(RichText::new(tr("Playlists")).strong());
            match nav_list(
                ui,
                Slot::Playlists,
                tr("Toutes les playlists"),
                self.listing(Slot::Playlists),
                self.playlist.as_ref(),
                "",
                self.playlist_targets(),
                None,
            ) {
                Pick::All => {
                    self.listening.close_editor();
                    self.playlist = None;
                    self.selection.clear();
                    self.pending_playlist = None;
                }
                Pick::Item(item) => self.choose_playlist(*item, false, ctx),
                Pick::Play(item) => self.choose_playlist(*item, true, ctx),
                Pick::More => self.load(Slot::Playlists, false, ctx),
                Pick::Media(media, choice) => self.media_choice(media, choice, ctx),
                Pick::None => {}
            }
            return;
        }
        let available = ui.available_height();
        let header = 28.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        let sections = [
            (NavigationSection::Artists, tr("Artistes")),
            (NavigationSection::Albums, tr("Albums")),
            (NavigationSection::Genres, tr("Genres")),
            (NavigationSection::Years, tr("Années")),
            (NavigationSection::Quality, tr("Qualité")),
        ];
        let count = self.interface.navigation_sections.len();
        let extra = (available - sections.len() as f32 * header).max(0.0);
        let share = if count == 0 {
            0.0
        } else {
            extra / count as f32
        };
        for (section, title) in sections {
            let open = self.interface.navigation_sections.contains(&section);
            let height = header + if open { share } else { 0.0 };
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_height(height);
                    if accordion_header(ui, title, open, header).clicked() {
                        if open {
                            self.interface.navigation_sections.remove(&section);
                        } else {
                            self.interface.navigation_sections.insert(section);
                        }
                        self.interface_changed(ctx);
                        if section == NavigationSection::Quality
                            && !open
                            && self.library_catalog().is_none()
                        {
                            let tracks = self.listing(Slot::Tracks);
                            if tracks.more || tracks.loading {
                                self.load(Slot::Tracks, true, ctx);
                            }
                        }
                    }
                    if !open {
                        return;
                    }
                    let body = ui.available_rect_before_wrap();
                    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(body));
                    content.set_clip_rect(ui.clip_rect().intersect(body));
                    let ui = &mut content;
                    match section {
                        NavigationSection::Artists => {
                            search_field(
                                ui,
                                &mut self.artist_search,
                                "rumby_artist_search",
                                tr("Chercher un artiste…"),
                                ui.available_width(),
                                false,
                            );
                            match nav_list(
                                ui,
                                Slot::Artists,
                                tr("Tous les artistes"),
                                self.listing(Slot::Artists),
                                self.artist.as_ref(),
                                &self.artist_search,
                                self.playlist_targets(),
                                None,
                            ) {
                                Pick::Item(item) => self.select_artist(Some(*item), ctx),
                                Pick::All => self.select_artist(None, ctx),
                                Pick::More => self.load(Slot::Artists, false, ctx),
                                Pick::Media(media, choice) => self.media_choice(media, choice, ctx),
                                _ => {}
                            }
                        }
                        NavigationSection::Albums => {
                            search_field(
                                ui,
                                &mut self.album_search,
                                "rumby_album_search",
                                tr("Chercher un album…"),
                                ui.available_width(),
                                false,
                            );
                            match nav_list(
                                ui,
                                Slot::Albums,
                                tr("Tous les albums"),
                                &self.listings[Slot::Albums as usize],
                                self.album.as_ref(),
                                &self.album_search,
                                PlaylistTargets::new(
                                    &self.listings[Slot::Playlists as usize].items,
                                    self.server.is_some() && !self.playlist_busy,
                                ),
                                Some(&mut self.album_selection),
                            ) {
                                Pick::Item(item) => self.select_album(Some(*item), ctx),
                                Pick::All => self.select_album(None, ctx),
                                Pick::More => self.load(Slot::Albums, false, ctx),
                                Pick::Media(media, choice) => self.media_choice(media, choice, ctx),
                                _ => {}
                            }
                        }
                        NavigationSection::Genres => {
                            if let Some(selected) = facet_list(
                                ui,
                                "genres",
                                tr("Tous les genres"),
                                &self.genres,
                                self.genre.as_ref(),
                                |genre| genre.clone(),
                            ) {
                                self.genre = selected;
                                self.show_library_view(LibraryView::Tracks, ctx);
                                self.artist_tracks = true;
                                self.selection.clear();
                                self.load(Slot::Tracks, true, ctx);
                            }
                        }
                        NavigationSection::Years => {
                            if let Some(selected) = facet_list(
                                ui,
                                "années",
                                tr("Toutes les années"),
                                &self.years,
                                self.year.as_ref(),
                                u32::to_string,
                            ) {
                                self.year = selected;
                                self.show_library_view(LibraryView::Tracks, ctx);
                                self.artist_tracks = true;
                                self.selection.clear();
                                self.load(Slot::Tracks, true, ctx);
                            }
                        }
                        NavigationSection::Quality => {
                            let qualities = &self.listing(Slot::Tracks).qualities;
                            if let Some(quality) =
                                quality_list(ui, qualities, self.quality.as_ref())
                                && quality != self.quality
                            {
                                self.select_quality(quality, ctx);
                            }
                        }
                    }
                },
            );
        }
    }

    fn library_slot(&self) -> Slot {
        match self.library_view {
            LibraryView::Tracks => Slot::Tracks,
            LibraryView::Artists => Slot::Artists,
            LibraryView::Albums => Slot::Albums,
        }
    }

    fn is_artist_overview(&self) -> bool {
        self.tab == Tab::Library
            && self.library_view == LibraryView::Tracks
            && self.artist.is_some()
            && self.album.is_none()
            && self.search.is_empty()
    }

    fn library_count(&self) -> Option<String> {
        let slot = if self.is_artist_overview() && !self.artist_tracks {
            Slot::Albums
        } else {
            self.library_slot()
        };
        let list = self.listing(slot);
        let total = list
            .total
            .or_else(|| (!list.items.is_empty()).then_some(list.items.len()))?;
        let count = match slot {
            Slot::Artists => matching_names(&list.items, &self.artist_search, None)
                .map_or(total, Iterator::count),
            Slot::Albums => {
                matching_names(&list.items, &self.album_search, None).map_or(total, Iterator::count)
            }
            _ => total,
        };
        let (singular, plural) = match slot {
            Slot::Artists => (tr("artiste"), tr("artistes")),
            Slot::Albums => (tr("album"), tr("albums")),
            _ => (tr("titre"), tr("titres")),
        };
        let noun = if count == 1 { singular } else { plural };
        Some(format!("{count} {noun}"))
    }

    fn content(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.tab == Tab::Queue {
            self.queue_view(ui, ctx);
            return;
        }
        if self.tab == Tab::Library {
            ui.horizontal(|ui| {
                let page = if self.is_artist_overview() {
                    LibraryPage::Artist {
                        tracks: self.artist_tracks,
                        order: self.interface.artist_album_order,
                    }
                } else if self.library_view == LibraryView::Tracks && self.library_is_filtered() {
                    if self.album.is_some() && self.artist.is_some() {
                        LibraryPage::ArtistAlbum
                    } else {
                        LibraryPage::Filtered
                    }
                } else {
                    LibraryPage::Collection(self.library_view)
                };
                match library_header(ui, page) {
                    Some(LibraryNavigation::Library) => {
                        self.genre = None;
                        self.year = None;
                        self.quality = None;
                        self.select_artist(None, ctx);
                    }
                    Some(LibraryNavigation::Artist) => self.select_album(None, ctx),
                    Some(LibraryNavigation::Tab(view)) => self.show_library_view(view, ctx),
                    Some(LibraryNavigation::ArtistTracks(tracks)) => {
                        self.artist_tracks = tracks;
                        self.pending_grid_item = None;
                    }
                    Some(LibraryNavigation::AlbumOrder(order)) => {
                        self.interface.artist_album_order = order;
                        self.pending_grid_item = None;
                        self.interface_changed(ctx);
                    }
                    None => {}
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(count) = self.library_count() {
                        ui.add(Label::new(muted(ui, &count)).truncate())
                            .on_hover_text(count);
                    }
                });
            });
            ui.separator();
        }
        let (title, slot) = if self.tab == Tab::Playlists {
            self.playlist
                .as_ref()
                .map_or((Some(tr("Playlists")), Slot::Playlists), |item| {
                    (Some(item.name.as_str()), Slot::PlaylistTracks)
                })
        } else {
            (
                self.album
                    .as_ref()
                    .or(self.artist.as_ref())
                    .map(|item| item.name.as_str()),
                self.library_slot(),
            )
        };
        if let Some(title) = title.map(str::to_owned)
            && let Some((media, choice)) = self.selection_header(ui, &title, ctx)
        {
            self.media_choice(media, choice, ctx);
        }
        if self.tab == Tab::Playlists {
            let previous = self.playlist.as_ref().map(|p| p.id.clone());
            self.personal_controls(ui);
            if previous.as_ref() != self.playlist.as_ref().map(|p| &p.id) {
                return;
            }
            self.playlist_controls(ui);
        }
        if self.playlist_busy {
            ui.spinner();
        } else if let Some(feedback) = &self.playlist_feedback {
            match feedback {
                Ok(note) => {
                    ui.label(muted(ui, note));
                }
                Err(error) => {
                    ui.label(RichText::new(error).color(palette(ui).warning));
                }
            }
        }
        match slot {
            Slot::Tracks => self.library_filter_labels(ui),
            Slot::PlaylistTracks => self.playlist_filter_bar(ui),
            _ => {}
        }
        if self.tab != Tab::Playlists && self.library_catalog().is_none() && self.server.is_none() {
            if self.connecting || self.sources.loading() {
                ui.spinner();
            } else {
                ui.label(muted(ui, tr("La bibliothèque est vide.")));
            }
            return;
        }
        if matches!(slot, Slot::Artists | Slot::Albums) {
            self.item_grid(ui, slot, None, ctx);
            return;
        }
        self.selection_overview(ui);
        if self.is_artist_overview() && !self.artist_tracks {
            self.item_grid(
                ui,
                Slot::Albums,
                Some(self.interface.artist_album_order),
                ctx,
            );
            return;
        }
        let order = self.ordered_items(slot);
        let active_item = self.active_item(slot);
        let listing = &self.listings[slot as usize];
        if let Some(error) = &listing.error {
            ui.label(RichText::new(error).color(palette(ui).warning));
            if ui.button(tr("Réessayer")).clicked() {
                self.load(slot, false, ctx);
                return;
            }
        }
        let visible = order.as_deref().map_or(listing.items.len(), <[usize]>::len);
        if visible == 0 {
            if listing.loading || (self.catalog.is_none() && self.sync_cancel.is_some()) {
                ui.spinner();
            } else if listing.error.is_none() {
                ui.label(muted(ui, tr("Aucun résultat.")));
            }
            return;
        }
        if self.tab == Tab::Playlists {
            let total = listing.total.unwrap_or(listing.items.len());
            let count = if slot == Slot::Playlists {
                msg!("{total} playlists", [total])
            } else if !self.playlist_filters.is_empty() {
                msg!("{visible} sur {total} titres", [visible, total])
            } else {
                msg!("{total} titres", [total])
            };
            let play = ui
                .horizontal(|ui| {
                    if slot == Slot::PlaylistTracks
                        && icon_button(
                            ui,
                            Icon::Play,
                            tr("Lire la playlist"),
                            true,
                            false,
                            IconButtonStyle::Framed,
                        )
                        .clicked()
                    {
                        return true;
                    }
                    ui.label(muted(ui, count));
                    false
                })
                .inner;
            if play {
                self.play_playlist(ctx);
                return;
            }
            ui.add_space(5.0);
        }

        if matches!(slot, Slot::Playlists) {
            ui.label(muted(
                ui,
                tr("Sélectionne une playlist dans la liste de gauche."),
            ));
            return;
        }

        let column_context = self.column_context(slot);
        let columns = self.interface.tables.get(column_context);
        let table = TrackTable::new(ui, columns);
        let column_update = table.header(ui, columns, true);
        let favorites = slot == Slot::PlaylistTracks
            && self
                .playlist
                .as_ref()
                .is_some_and(|p| p.id == super::listening::FAVORITES);
        let edit_playlist = slot == Slot::PlaylistTracks
            && self
                .playlist
                .as_ref()
                .is_some_and(Item::is_editable_playlist)
            && self.server.is_some()
            && !self.playlist_busy;
        let list_scope = (
            self.tab,
            self.artist.as_ref().map(|item| &item.id),
            self.album.as_ref().map(|item| &item.id),
            self.playlist.as_ref().map(|item| &item.id),
            &self.search,
            &self.genre,
            self.year,
            self.quality,
            (slot == Slot::PlaylistTracks).then_some(&self.playlist_filters),
        );
        self.selection.enter(egui::Id::new((
            "track-selection",
            list_scope,
            listing.reset_version,
        )));
        let remove =
            (favorites || edit_playlist) && self.playlist_dialog.is_none() && delete_pressed(ui);
        if self.selection.extending {
            self.follow_playing = false;
        }
        let center = if self.follow_playing && !remove {
            active_item.and_then(|index| {
                order.as_deref().map_or(Some(index), |indices| {
                    indices.iter().position(|&item| item == index)
                })
            })
        } else {
            None
        };
        if let Some(active) = active_item.filter(|_| center.is_some()) {
            self.selection.click(active, None, egui::Modifiers::NONE);
            self.follow_playing = false;
        }
        let menu = RowMenu {
            playlists: self.playlist_targets(),
            edit_playlist,
            favorites,
            ..Default::default()
        };
        let mut action = None;
        let mut more = false;
        let tail = usize::from(listing.more || listing.loading);
        ScrollArea::vertical()
            .id_salt(("tracks", list_scope))
            .auto_shrink([false, false])
            .show_rows(ui, TRACK_ROW, visible + tail, |ui, range| {
                if let Some(target) = center {
                    center_track_row(ui, range.start, target);
                }
                for row in range {
                    if row >= visible {
                        if listing.loading {
                            ui.spinner();
                        } else {
                            more = ui.button(tr("Afficher plus de titres")).clicked();
                        }
                        continue;
                    }
                    let index = order.as_deref().map_or(row, |indices| indices[row]);
                    let item = &listing.items[index];
                    let selected = self.selection.indices.contains(&index);
                    if let Some(operation) = table.row(
                        ui,
                        row,
                        index,
                        &Track::from(item),
                        Some(item),
                        active_item == Some(index),
                        selected,
                        RowMenu {
                            batch: selected && self.selection.indices.len() > 1,
                            ..menu
                        },
                    ) {
                        action = Some((row, index, operation));
                    }
                }
            });
        if let Some(columns) = column_update {
            *self.interface.tables.get_mut(column_context) = columns;
            self.interface_changed(ctx);
        }
        if more {
            self.load(slot, false, ctx);
        }
        if remove {
            egui::Popup::close_all(ctx);
            self.remove_playlist_entries(order.as_deref(), ctx);
            return;
        }
        let Some((row, index, operation)) = action else {
            return;
        };
        if matches!(operation, RowOperation::Select) {
            self.selection
                .click(index, order.as_deref(), ui.input(|input| input.modifiers));
            return;
        }
        self.selection.context(index);
        let item = &self.listing(slot).items[index];
        let track = Track::from(item);
        match operation {
            RowOperation::Play if item.is_audio() => self.play_from_listing(slot, row, ctx),
            RowOperation::Play => {
                self.error = Some(tr("Cette entrée ne contient pas de piste audio.").into())
            }
            RowOperation::Artist => self.open_track_artist(&track, ctx),
            RowOperation::Album => self.open_track_album(&track, ctx),
            RowOperation::Media(choice) => {
                let listing = self.listing(slot);
                let tracks = self
                    .selection
                    .ordered(order.as_deref())
                    .into_iter()
                    .map(|index| &listing.items[index])
                    .filter(|item| item.is_audio())
                    .map(|item| Media::Track(Box::new(Track::from(item))))
                    .collect();
                self.media_choice(Media::Many(tracks), choice, ctx);
            }
            RowOperation::ArtistMenu(choice) => {
                if let Some(id) = track.artist_id {
                    self.media_choice(Media::Artist(id), choice, ctx);
                }
            }
            RowOperation::AlbumMenu(choice) => {
                if let Some(id) = track.album_id {
                    self.media_choice(Media::Album(id), choice, ctx);
                }
            }
            RowOperation::PlaylistEntry(None) => {
                self.remove_playlist_entries(order.as_deref(), ctx)
            }
            RowOperation::PlaylistEntry(Some(direction)) => {
                if let Some((playlist, entry)) = self.playlist.as_ref().zip(track.playlist_item_id)
                {
                    self.edit_playlist(
                        Edit::Move {
                            id: playlist.id.clone(),
                            entry,
                            direction,
                        },
                        ctx,
                    );
                }
            }
            _ => {}
        }
    }

    fn remove_playlist_entries(&mut self, order: Option<&[usize]>, ctx: &Context) {
        if self
            .playlist
            .as_ref()
            .is_some_and(|p| p.id == super::listening::FAVORITES)
        {
            self.remove_favorites();
            return;
        }
        let Some(playlist) = self
            .playlist
            .as_ref()
            .filter(|item| item.is_editable_playlist())
        else {
            return;
        };
        let listing = self.listing(Slot::PlaylistTracks);
        let entries: Vec<_> = self
            .selection
            .ordered(order)
            .into_iter()
            .filter_map(|index| listing.items.get(index)?.playlist_item_id.clone())
            .collect();
        if !entries.is_empty() {
            self.edit_playlist(
                Edit::Remove {
                    id: playlist.id.clone(),
                    entries,
                },
                ctx,
            );
        }
    }

    fn library_is_filtered(&self) -> bool {
        self.artist.is_some()
            || self.album.is_some()
            || self.genre.is_some()
            || self.year.is_some()
            || self.quality.is_some()
            || !self.search.is_empty()
    }

    fn library_filter_labels(&self, ui: &mut Ui) {
        if !self.library_is_filtered() {
            return;
        }
        let year = self.year.map(|year| year.to_string());
        let quality = self.quality.map(QualityFilter::label);
        let filters = [
            (
                Filter::Artist,
                self.artist.as_ref().map(|item| item.name.as_str()),
            ),
            (
                Filter::Album,
                self.album.as_ref().map(|item| item.name.as_str()),
            ),
            (Filter::Genre, self.genre.as_deref()),
            (Filter::Year, year.as_deref()),
            (Filter::Quality, quality.as_deref()),
            (
                Filter::Search,
                Some(self.search.as_str()).filter(|text| !text.is_empty()),
            ),
        ];
        ui.horizontal_wrapped(|ui| filter_labels(ui, filters));
    }

    fn playlist_filter_bar(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut reset = false;
        let facets = &self.listings[Slot::PlaylistTracks as usize].facets;
        let filters = &mut self.playlist_filters;
        ui.horizontal_wrapped(|ui| {
            ui.menu_button(tr("Filtrer"), |ui| {
                if let Some(artist) = filter_options(ui, Filter::Artist, &facets.artists) {
                    filters.artist = Some(artist);
                    changed = true;
                }
                if let Some(album) = filter_options(ui, Filter::Album, &facets.albums) {
                    filters.album = Some(album);
                    changed = true;
                }
                if let Some(genre) = filter_options(ui, Filter::Genre, &facets.genres) {
                    filters.genre = Some(genre);
                    changed = true;
                }
                if let Some(year) = filter_options(ui, Filter::Year, &facets.years) {
                    filters.year = Some(year);
                    changed = true;
                }
                if changed {
                    ui.close();
                }
            });
            let year = filters.year.map(|year| year.to_string());
            reset = filter_return(
                ui,
                tr(BACK_TO_PLAYLIST),
                [
                    (Filter::Artist, filters.artist.as_deref()),
                    (Filter::Album, filters.album.as_deref()),
                    (Filter::Genre, filters.genre.as_deref()),
                    (Filter::Year, year.as_deref()),
                    (
                        Filter::Search,
                        Some(filters.search.as_str()).filter(|text| !text.is_empty()),
                    ),
                ],
            );
        });
        if reset {
            self.playlist_filters = PlaylistFilters::default();
            self.playlist_search_input.clear();
            changed = true;
        }
        if changed {
            self.playlist_filters_changed();
        }
    }

    fn selection_header(
        &mut self,
        ui: &mut Ui,
        title: &str,
        ctx: &Context,
    ) -> Option<(Media, MediaChoice)> {
        let item = if self.tab == Tab::Library {
            self.album.as_ref().or(self.artist.as_ref())
        } else {
            self.playlist.as_ref()
        };
        let mut menu = None;
        let mut preview = None;
        let media = || {
            let id = item.unwrap().id.clone();
            if self.tab == Tab::Playlists {
                Media::Playlist(id)
            } else if self.album.is_some() {
                Media::Album(id)
            } else {
                Media::Artist(id)
            }
        };
        ui.horizontal(|ui| {
            if let (Some(cover), Some(item)) = (&self.selection_cover, item) {
                let response = ui
                    .add(
                        egui::Image::new(cover)
                            .fit_to_exact_size(Vec2::splat(100.0))
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text(tr("Double-clic pour agrandir"));
                if response.double_clicked() {
                    preview = Some((
                        cover.clone(),
                        item.cover()
                            .unwrap_or_else(|| super::CoverKey::new(&item.id, "")),
                    ));
                }
                if let Some(choice) = media_context_menu(&response, self.playlist_targets(), true) {
                    menu = Some((media(), choice));
                }
            }
            ui.vertical(|ui| {
                let title =
                    ui.add(Label::new(RichText::new(title).strong()).sense(egui::Sense::click()));
                if let Some(item) = item {
                    if let Some(choice) = media_context_menu(&title, self.playlist_targets(), true)
                    {
                        menu = Some((media(), choice));
                    }
                    let detail = self.selection_info.as_ref();
                    let year = detail
                        .and_then(|item| item["ProductionYear"].as_u64())
                        .or(item.production_year.map(u64::from));
                    let performer = detail
                        .and_then(|item| item["AlbumArtist"].as_str())
                        .or(item.album_artist.as_deref());
                    let genres = detail
                        .and_then(|item| item["Genres"].as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(serde_json::Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .or_else(|| item.genres.as_ref().map(|genres| genres.join(", ")));
                    let mut fields = Vec::new();
                    if let Some(performer) = performer.filter(|value| !value.is_empty()) {
                        fields.push(performer.to_string());
                    }
                    if let Some(year) = year {
                        fields.push(year.to_string());
                    }
                    if let Some(genres) = genres.filter(|value| !value.is_empty()) {
                        fields.push(genres);
                    }
                    if !fields.is_empty() {
                        ui.label(muted(ui, fields.join(" · ")));
                    }
                }
            });
        });
        if let Some((image, key)) = preview {
            self.open_artwork(title.to_owned(), image, Some(Artwork::Emby(key)), ctx);
        }
        menu
    }

    fn selection_overview(&self, ui: &mut Ui) {
        if self.tab == Tab::Library
            && let Some(item) = self.album.as_ref().or(self.artist.as_ref())
        {
            let overview = self
                .selection_info
                .as_ref()
                .and_then(|detail| detail["Overview"].as_str())
                .or(item.overview.as_deref())
                .filter(|text| !text.is_empty());
            if let Some(overview) = overview {
                let id = ("overview", &item.id);
                if self.album.is_some() {
                    ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(130.0)
                        .show(ui, |ui| {
                            ui.label(overview);
                        });
                } else {
                    artist_overview(ui, egui::Id::new(id), overview);
                }
            } else if let Some(error) = &self.selection_error {
                ui.label(muted(ui, error));
            }
        }
    }

    fn item_grid(
        &mut self,
        ui: &mut Ui,
        slot: Slot,
        album_order: Option<ArtistAlbumOrder>,
        ctx: &Context,
    ) {
        let order = album_order.map(|order| self.ordered_artist_albums(order));
        let list = &self.listings[slot as usize];
        let artists = slot == Slot::Artists;
        let filter = if artists {
            &self.artist_search
        } else {
            &self.album_search
        };
        let scope = egui::Id::new((
            "library-grid",
            slot as usize,
            self.artist.as_ref().map(|item| &item.id),
            filter,
            album_order,
        ));
        self.selection.enter(egui::Id::new((
            "grid-selection",
            slot as usize,
            self.artist.as_ref().map(|item| &item.id),
            filter,
            list.reset_version,
        )));
        let matched = matching_names(&list.items, filter, order.as_deref())
            .map(|matches| matches.collect::<Vec<_>>());
        let indices = matched.as_deref().or(order.as_deref());
        let count = indices.map_or(list.items.len(), <[usize]>::len);
        let mut picked = None;
        let mut clicked_image = None;
        let mut preview = None;
        let mut menu = None;
        let mut selection_click = None;
        let mut more = false;
        let mut requested = Vec::new();
        let columns = (ui.available_width() / 156.0).floor().max(1.0) as usize;
        let width =
            ((ui.available_width() - (columns - 1) as f32 * 8.0) / columns as f32).min(192.0);
        let rows = count.div_ceil(columns);
        let status = list.more || list.loading || list.error.is_some();
        ScrollArea::vertical().id_salt(scope).show_rows(
            ui,
            width + 44.0,
            rows + usize::from(status),
            |ui, range| {
                for row in range {
                    if row == rows {
                        if list.loading {
                            ui.spinner();
                        } else if ui
                            .button(if list.error.is_some() {
                                tr("Réessayer")
                            } else {
                                tr("Afficher plus")
                            })
                            .clicked()
                        {
                            more = true;
                        }
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for index in row * columns..((row + 1) * columns).min(count) {
                            let index = indices.map_or(index, |items| items[index]);
                            let item = &list.items[index];
                            let key = item.cover();
                            let cover = key
                                .as_ref()
                                .and_then(|key| self.grid_covers.get(key))
                                .and_then(Option::as_ref);
                            if let Some(key) = &key
                                && !self.grid_covers.contains_key(key)
                            {
                                requested.push(key.clone());
                            }
                            let selected = !artists && self.selection.indices.contains(&index);
                            let (response, art) = ui
                                .push_id(&item.id, |ui| {
                                    item_tile(ui, item, cover, width, !artists, selected)
                                })
                                .inner;
                            if let Some(choice) =
                                media_context_menu(&response, self.playlist_targets(), true)
                            {
                                menu = Some((index, choice));
                            } else if !artists && response.secondary_clicked() {
                                selection_click = Some((index, None));
                            } else if !artists
                                && response.clicked()
                                && let modifiers = ui.input(|input| input.modifiers)
                                && (modifiers.command || modifiers.ctrl || modifiers.shift)
                            {
                                selection_click = Some((index, Some(modifiers)));
                            } else {
                                match tile_click(&response, art, cover.is_some()) {
                                    Some(TileClick::Preview) => {
                                        if let Some((texture, key)) = cover.zip(key) {
                                            preview =
                                                Some((item.name.clone(), texture.clone(), key));
                                        }
                                    }
                                    Some(TileClick::WaitForDoubleClick) => {
                                        clicked_image = Some(item.clone())
                                    }
                                    Some(TileClick::Open) => picked = Some(item.clone()),
                                    None => {}
                                }
                            }
                        }
                    });
                }
            },
        );
        if let Some((index, modifiers)) = selection_click {
            self.pending_grid_item = None;
            if let Some(modifiers) = modifiers {
                self.selection.click(index, indices, modifiers);
            } else {
                self.selection.context(index);
            }
        }
        let media = menu.map(|(index, choice)| {
            let media = if artists {
                Media::Artist(list.items[index].id.clone())
            } else {
                self.selection.context(index);
                Media::Many(
                    self.selection
                        .ordered(indices)
                        .into_iter()
                        .map(|index| Media::Album(list.items[index].id.clone()))
                        .collect(),
                )
            };
            (media, choice)
        });
        for key in requested {
            self.request_grid_cover(key, ctx);
        }
        let now = ctx.input(|input| input.time);
        if let Some((title, image, key)) = preview {
            self.pending_grid_item = None;
            self.open_artwork(title, image, Some(Artwork::Emby(key)), ctx);
        } else if let Some(item) = clicked_image {
            // Give egui one double-click interval before opening the item on a single click.
            let delay = ctx.options(|options| options.input_options.max_double_click_delay);
            self.pending_grid_item = Some((scope, now + delay, item));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
        } else if self
            .pending_grid_item
            .as_ref()
            .is_some_and(|(id, _, _)| *id != scope)
        {
            self.pending_grid_item = None;
        } else if picked.is_none()
            && let Some((_, _, item)) = self
                .pending_grid_item
                .take_if(|(_, deadline, _)| now >= *deadline)
        {
            picked = Some(item);
        }
        if let Some((media, choice)) = media {
            self.pending_grid_item = None;
            self.media_choice(media, choice, ctx);
        }
        if let Some(item) = picked {
            if artists {
                self.select_artist(Some(item), ctx);
            } else {
                self.select_album(Some(item), ctx);
            }
        }
        if more {
            self.load(slot, false, ctx);
        }
    }

    fn queue_view(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(RichText::new(tr("File d’attente")).strong());
        if ui
            .add_enabled(
                self.has_queued_tracks(),
                egui::Button::new(tr("Vider la file d’attente")),
            )
            .clicked()
            && let Err(error) = self.clear_queue()
        {
            self.error = Some(msg!(
                "Impossible d’enregistrer la file d’attente · {error}",
                [error]
            ));
        }
        if self.awaiting_scoped_catalog() {
            ui.label(muted(ui, tr("Actualisation des dossiers synchronisés…")));
            return;
        }
        ui.label(muted(
            ui,
            msg!("{} titre(s) à suivre", [], self.queue.len()),
        ));
        if self.queue.is_empty() {
            ui.label(muted(ui,
                tr("Clic droit sur un titre, un album, un artiste ou une playlist pour le mettre en file d’attente."),
            ));
            return;
        }
        ui.add_space(8.0);
        let columns = self.interface.tables.get(ColumnContext::Queue);
        let table = TrackTable::new(ui, columns);
        let column_update = table.header(ui, columns, false);
        let mut action = None;
        let batch_can_add = self.selection.indices.iter().any(|&index| {
            self.queue
                .get(index)
                .is_some_and(|track| matches!(track.source, TrackSource::Emby(_)))
        });
        ScrollArea::vertical().id_salt("queue").show_rows(
            ui,
            TRACK_ROW,
            self.queue.len(),
            |ui, range| {
                for index in range {
                    let selected = self.selection.indices.contains(&index);
                    if let Some(operation) = table.row(
                        ui,
                        index,
                        index,
                        &self.queue[index],
                        None,
                        false,
                        selected,
                        RowMenu {
                            playlists: self.playlist_targets(),
                            queue: true,
                            batch: selected && self.selection.indices.len() > 1,
                            batch_can_add,
                            ..Default::default()
                        },
                    ) {
                        action = Some((index, operation));
                    }
                }
            },
        );
        if let Some(columns) = column_update {
            *self.interface.tables.get_mut(ColumnContext::Queue) = columns;
            self.interface_changed(ctx);
        }
        if self.playlist_dialog.is_none() && delete_pressed(ui) {
            egui::Popup::close_all(ctx);
            self.remove_queued_selection();
            return;
        }
        let Some((index, operation)) = action else {
            return;
        };
        if matches!(operation, RowOperation::Select) {
            self.selection
                .click(index, None, ui.input(|input| input.modifiers));
            return;
        }
        self.selection.context(index);
        match operation {
            RowOperation::Artist => self.open_track_artist(&self.queue[index].clone(), ctx),
            RowOperation::Album => self.open_track_album(&self.queue[index].clone(), ctx),
            RowOperation::Play => {
                if let Some(track) = self.queue.remove(index) {
                    self.selection.clear();
                    self.play_direct(track, ctx);
                }
            }
            RowOperation::Media(choice) => {
                let tracks = self
                    .selection
                    .indices
                    .iter()
                    .filter_map(|&index| self.queue.get(index))
                    .map(|track| Media::Track(Box::new(track.clone())))
                    .collect();
                self.media_choice(Media::Many(tracks), choice, ctx);
            }
            RowOperation::ArtistMenu(choice) => {
                if let Some(id) = self.queue[index].artist_id.clone() {
                    self.media_choice(Media::Artist(id), choice, ctx);
                }
            }
            RowOperation::AlbumMenu(choice) => {
                if let Some(id) = self.queue[index].album_id.clone() {
                    self.media_choice(Media::Album(id), choice, ctx);
                }
            }
            RowOperation::Remove => self.remove_queued_selection(),
            RowOperation::Up if index > 0 => {
                self.queue.swap(index, index - 1);
                self.selection.click(index - 1, None, egui::Modifiers::NONE);
            }
            RowOperation::Down if index + 1 < self.queue.len() => {
                self.queue.swap(index, index + 1);
                self.selection.click(index + 1, None, egui::Modifiers::NONE);
            }
            _ => {}
        }
    }

    fn remove_queued_selection(&mut self) {
        if self.selection.indices.is_empty() {
            return;
        }
        let mut index = 0;
        self.queue.retain(|_| {
            let keep = !self.selection.indices.contains(&index);
            index += 1;
            keep
        });
        self.selection.clear();
    }

    fn details(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(RichText::new(tr("À l’écoute")).strong());
        ui.add_space(6.0);
        let metadata_height = if self.current.is_some() { 96.0 } else { 26.0 };
        let mut split = self.interface.playing_split;
        let (cover, lyrics) = playing_split(ui, &mut split, metadata_height);
        if split != self.interface.playing_split {
            self.interface.playing_split = split;
            self.interface_changed(ctx);
        }

        let details_id = self.detail_version;
        let mut cover_ui =
            ui.new_child(egui::UiBuilder::new().id_salt("cover-pane").max_rect(cover));
        cover_ui.set_clip_rect(ui.clip_rect().intersect(cover));
        let size = cover
            .width()
            .min((cover.height() - metadata_height).max(64.0));
        ScrollArea::vertical()
            .id_salt(("playing-details", details_id))
            .auto_shrink([false, false])
            .show(&mut cover_ui, |ui| {
                self.playing_details(ui, size, ctx);
            });

        let mut lyrics_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("lyrics-pane")
                .max_rect(lyrics),
        );
        lyrics_ui.set_clip_rect(ui.clip_rect().intersect(lyrics));
        self.playing_lyrics(&mut lyrics_ui);
    }

    fn playing_details(&mut self, ui: &mut Ui, size: f32, ctx: &Context) {
        let colors = palette(ui);
        let size = size.min(ui.available_width());
        self.enhance_playing_cover(size, ctx);
        let (id, slot) = ui.allocate_space(egui::vec2(ui.available_width(), size));
        let rect = egui::Rect::from_center_size(slot.center(), Vec2::splat(size));
        let response = ui.interact(
            rect,
            id,
            if self.cover.is_some() {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        ui.painter().rect_filled(rect, 9.0, colors.control);
        let targets = self.playlist_targets();
        let mut action = None;
        let mut destination = None;
        if let Some(cover) = &self.cover {
            paint_fit(ui, rect, cover);
            let response = response.on_hover_text(tr("Double-clic pour agrandir"));
            if let Some(track) = &self.current {
                if let Some(choice) = media_context_menu(
                    &response,
                    targets,
                    matches!(&track.source, TrackSource::Emby(_)),
                ) {
                    action = Some((Media::Track(Box::new(track.clone())), choice));
                }
                if response.double_clicked() {
                    self.open_artwork(
                        track.title.clone(),
                        cover.clone(),
                        self.playing_artwork.clone(),
                        ctx,
                    );
                }
            }
        } else {
            let p = ui.painter();
            for fraction in [0.18, 0.25, 0.32] {
                p.circle_stroke(
                    rect.center(),
                    size * fraction,
                    Stroke::new(1.0_f32, colors.border),
                );
            }
            p.circle_filled(rect.center(), size * 0.055, colors.accent);
        }
        ui.add_space(4.0);
        let targets = self.playlist_targets();
        if let Some(track) = &self.current {
            let title = ui
                .add(
                    Label::new(RichText::new(&track.title).strong())
                        .truncate()
                        .sense(egui::Sense::click()),
                )
                .on_hover_text(&track.title);
            if let Some(choice) = media_context_menu(
                &title,
                targets,
                matches!(&track.source, TrackSource::Emby(_)),
            ) {
                action = Some((Media::Track(Box::new(track.clone())), choice));
            }
            for (name, id, artist) in [
                (&track.artist, track.artist_id.as_ref(), true),
                (&track.album, track.album_id.as_ref(), false),
            ] {
                if !name.is_empty() {
                    let linked =
                        id.is_some() || (artist && matches!(&track.source, TrackSource::Emby(_)));
                    let text = if linked {
                        RichText::new(name).color(colors.link)
                    } else {
                        muted(ui, name)
                    };
                    let response = ui
                        .add(
                            Label::new(text)
                                .truncate()
                                .selectable(false)
                                .sense(if linked {
                                    egui::Sense::click()
                                } else {
                                    egui::Sense::hover()
                                }),
                        )
                        .on_hover_text(name);
                    let response = if linked {
                        response.on_hover_cursor(egui::CursorIcon::PointingHand)
                    } else {
                        response
                    };
                    if response.clicked() {
                        destination = if artist {
                            self.track_artist(track)
                                .map(|item| (NavigationSection::Artists, item))
                        } else {
                            self.track_album(track)
                                .map(|item| (NavigationSection::Albums, item))
                        };
                    }
                    if let Some(id) = id
                        && let Some(choice) = media_context_menu(&response, targets, true)
                    {
                        action = Some((
                            if artist {
                                Media::Artist(id.clone())
                            } else {
                                Media::Album(id.clone())
                            },
                            choice,
                        ));
                    }
                }
            }
        } else {
            ui.label(muted(ui, tr("Aucun morceau en cours")));
        }
        if let Some((section, item)) = destination {
            self.open_playing_section(section, ctx);
            if section == NavigationSection::Artists {
                self.select_artist(Some(item), ctx);
            } else {
                self.select_album(Some(item), ctx);
            }
        }
        if let Some((media, choice)) = action {
            self.media_choice(media, choice, ctx);
        }
        if let Some(format) = &self.playback.technical {
            ui.add_space(4.0);
            let open_quality = ui
                .horizontal_wrapped(|ui| {
                    let container = format
                        .container
                        .split(',')
                        .next()
                        .filter(|name| *name != "-")
                        .unwrap_or_default()
                        .to_uppercase();
                    let codec =
                        if container.is_empty() || container.eq_ignore_ascii_case(&format.codec) {
                            format.codec.clone()
                        } else {
                            format!("{} · {container}", format.codec)
                        };
                    let mut clicked = false;
                    for label in [
                        Some(codec),
                        (format.rate > 0).then(|| khz(format.rate)),
                        (format.bitrate > 0)
                            .then(|| format!("{} kb/s", format.bitrate.div_ceil(1000))),
                        (format.bits > 0).then(|| format!("{} bits", format.bits)),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        clicked |= ui
                            .link(label)
                            .on_hover_text(tr("Voir les titres de cette qualité"))
                            .clicked();
                    }
                    if format.channels > 0 {
                        ui.label(muted(ui, msg!("{} canaux", [], format.channels)));
                    }
                    if format.bpm > 0.0 {
                        ui.label(muted(ui, format!("{} BPM", format.bpm)));
                    }
                    clicked
                })
                .inner;
            if open_quality {
                let quality = self.playing_quality(format);
                self.open_playing_section(NavigationSection::Quality, ctx);
                self.album = None;
                self.search.clear();
                self.search_input.clear();
                self.select_quality(Some(quality), ctx);
            }
        }
    }

    fn open_playing_section(&mut self, section: NavigationSection, ctx: &Context) {
        if self.interface.navigation_sections.insert(section) {
            self.interface_changed(ctx);
        }
        self.genre = None;
        self.year = None;
        self.quality = None;
        if section != NavigationSection::Artists && self.artist.take().is_some() {
            self.load(Slot::Albums, true, ctx);
        }
    }

    pub(super) fn player_shortcuts(&mut self, ctx: &Context) {
        use egui::Key;
        for key in player_keys(ctx) {
            match key {
                Key::Space if self.current.is_some() || self.can_go_next() => {
                    self.toggle_playback(ctx)
                }
                Key::PageUp if self.can_go_next() => self.next(ctx),
                Key::PageDown => self.previous_track(ctx),
                Key::F
                    if self.interface.mini_player
                        && ctx.viewport_id() == egui::ViewportId::ROOT =>
                {
                    self.fullscreen_from_mini(ctx);
                }
                Key::F if self.interface.karaoke.detached && self.karaoke.open => {
                    let id = super::windows::stage_id();
                    let fullscreen = ctx.input(|i| {
                        i.raw
                            .viewports
                            .get(&id)
                            .and_then(|v| v.fullscreen)
                            .unwrap_or(false)
                    });
                    ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Fullscreen(!fullscreen));
                }
                Key::F => self.karaoke.toggle_fullscreen(ctx),
                Key::K => {
                    if !self.interface.karaoke.detached && self.current.is_some() {
                        self.set_mini_player(ctx, false);
                    }
                    self.karaoke.toggle(ctx, self.current.is_some());
                }
                _ => {}
            }
        }
    }

    fn playing_lyrics(&mut self, ui: &mut Ui) {
        let colors = palette(ui);
        ui.label(RichText::new(tr("Paroles")).strong());
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.current.is_some(), Button::new(tr("Karaoké")))
                .on_hover_text(tr("Karaoké (K)"))
                .clicked()
            {
                self.karaoke.open();
            }
            self.instrumental_button(ui);
        });
        if self.loading_details {
            ui.spinner();
            return;
        }
        if self.lyrics.is_empty() {
            if let Some(track) = &self.current {
                if matches!(track.source, TrackSource::File(_)) {
                    ui.label(muted(ui, tr("Aucune parole disponible.")));
                } else if ui
                    .button(tr("Lire les paroles intégrées au flux"))
                    .clicked()
                {
                    let track = track.clone();
                    let server = self.server.clone();
                    let version = self.detail_version;
                    self.loading_details = true;
                    self.background(ui.ctx(), move || {
                        super::Message::StreamLyrics(
                            version,
                            super::library::stream_lyrics(&track, server.as_ref()),
                        )
                    });
                }
            }
            return;
        }
        let active = super::karaoke::active_line(&self.lyrics, self.playback.position());
        ScrollArea::vertical()
            .id_salt(("lyrics", self.detail_version))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, lyric) in self.lyrics.iter().enumerate() {
                    let text = if Some(index) == active {
                        RichText::new(&lyric.text).strong().color(colors.highlight)
                    } else {
                        muted(ui, &lyric.text)
                    };
                    let line = ui.label(text);
                    if Some(index) == active && active != self.lyric_line {
                        line.scroll_to_me(Some(Align::Center));
                    }
                }
            });
        self.lyric_line = active;
    }

    pub(super) fn transport_buttons(&mut self, ui: &mut Ui, ctx: &Context, with_playlists: bool) {
        let has_track = self.current.is_some();
        if icon_button(
            ui,
            Icon::Previous,
            tr("Précédent"),
            !self.history.is_empty() || self.playback.position() > 3.0,
            false,
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            self.previous(ctx);
        }
        let (control, label) = if self.playback.running() {
            (Icon::Pause, tr("Pause"))
        } else if self.playback.paused {
            (Icon::Play, tr("Reprendre"))
        } else {
            (Icon::Play, tr("Lire"))
        };
        if icon_button(
            ui,
            control,
            label,
            has_track || self.can_go_next(),
            false,
            IconButtonStyle::Primary,
        )
        .clicked()
        {
            self.toggle_playback(ctx);
        }
        if icon_button(
            ui,
            Icon::Next,
            tr("Suivant"),
            self.can_go_next(),
            false,
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            self.next(ctx);
        }
        if icon_button(
            ui,
            Icon::Stop,
            tr("Arrêter"),
            has_track,
            false,
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            self.stop_playback();
        }
        ui.add(egui::Separator::default().spacing(6.0));
        if icon_button(
            ui,
            Icon::Shuffle,
            if self.playback_modes.shuffle {
                tr("Désactiver la lecture aléatoire")
            } else {
                tr("Activer la lecture aléatoire")
            },
            true,
            self.playback_modes.shuffle,
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            self.set_shuffle(!self.playback_modes.shuffle);
        }
        let label = match self.playback_modes.repeat {
            RepeatMode::Off => tr("Répétition désactivée"),
            RepeatMode::All => tr("Répéter la file"),
            RepeatMode::One => tr("Répéter le titre"),
        };
        if icon_button(
            ui,
            Icon::Repeat(self.playback_modes.repeat == RepeatMode::One),
            label,
            true,
            self.playback_modes.repeat != RepeatMode::Off,
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            self.set_repeat(match self.playback_modes.repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            });
        }
        if with_playlists {
            self.playlist_button(ui);
        }
    }

    fn transport(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 38.0;
            self.transport_buttons(ui, ctx, true);
            self.playback.meters.show(ui);
            self.transport_timeline(ui);
        });
        if let Some(error) = &self.error {
            ui.add_space(f32::from(PLAYBACK_PADDING));
            let mut dismiss = false;
            ui.horizontal(|ui| {
                let first = error.lines().last().unwrap_or(error);
                ui.add(Label::new(RichText::new(first).color(palette(ui).warning)).truncate())
                    .on_hover_text(error);
                dismiss = ui.small_button(tr("Fermer")).clicked();
            });
            if dismiss {
                self.error = None;
            }
        }
    }

    pub(super) fn transport_timeline(&mut self, ui: &mut Ui) {
        let mut position = self
            .pending_seek
            .unwrap_or_else(|| self.playback.position());
        let seek = timeline(
            ui,
            &mut position,
            self.playback.duration,
            self.current.is_some(),
            self.waveform.peaks(),
        );
        if seek.changed() {
            self.pending_seek = Some(position);
        }
        if seek.drag_stopped() || (seek.changed() && !seek.dragged()) {
            self.pending_seek = None;
            self.seek(position);
        }
    }

    fn output_name(&self) -> &str {
        if self.draft_audio.target.is_empty() {
            self.default_output_name()
        } else {
            self.outputs
                .iter()
                .find(|(id, _)| *id == self.draft_audio.target)
                .map_or(self.draft_audio.target.as_str(), |(_, label)| {
                    label.as_str()
                })
        }
    }

    fn default_output_name(&self) -> &'static str {
        #[cfg(windows)]
        if self.draft_audio.backend == crate::audio::windows::Backend::Asio {
            return tr("Premier pilote ASIO");
        }
        tr("Sortie par défaut")
    }

    pub(super) fn show_settings(&mut self, ui: &mut Ui) {
        if ui.input(|input| {
            input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
        }) {
            self.close_settings(ui.ctx());
            return;
        }
        Panel::bottom("settings-footer")
            .resizable(false)
            .frame(surface(palette(ui).panel, 12))
            .show_inside(ui, |ui| {
                let close = ui
                    .with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(accent(ui, tr("Enregistrer les réglages"))).clicked()
                            && self.save_settings(ui.ctx())
                        {
                            return true;
                        }
                        ui.button(tr("Annuler")).clicked()
                    })
                    .inner;
                if close {
                    self.close_settings(ui.ctx());
                }
                if let Some(error) = &self.preferences_error {
                    ui.label(RichText::new(error).color(palette(ui).warning));
                }
            });
        Panel::top("settings-sections")
            .resizable(false)
            .frame(surface(palette(ui).panel, 12))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    for (page, label) in [
                        (SettingsPage::General, tr("Général")),
                        (SettingsPage::Sources, tr("Sources musicales")),
                        (SettingsPage::Appearance, tr("Apparence")),
                        (SettingsPage::Karaoke, tr("Karaoké")),
                    ] {
                        ui.selectable_value(&mut self.settings_page, page, label);
                    }
                });
            });
        if self.settings_page == SettingsPage::Sources {
            self.source_editor(ui);
            return;
        }
        egui::CentralPanel::default()
            .frame(surface(palette(ui).background, 14))
            .show_inside(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(("settings-content", self.settings_page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.settings_page == SettingsPage::Karaoke {
                            self.draft_karaoke.panel(
                                ui,
                                &self.karaoke.music.genre,
                                self.current
                                    .as_ref()
                                    .map_or("", |track| track.artist.as_str()),
                            );
                        } else if self.settings_page == SettingsPage::Appearance {
                            if let Some(theme) =
                                appearance::gallery(ui, self.draft_theme, &self.system_palettes)
                            {
                                self.preview_theme(theme, ui.ctx());
                            }
                        } else {
                            let ctx = ui.ctx().clone();
                            self.settings_content(ui, &ctx);
                        }
                    });
            });
    }

    fn playlist_targets(&self) -> PlaylistTargets<'_> {
        PlaylistTargets {
            items: &self.listing(Slot::Playlists).items,
            can_create: self.server.is_some() && !self.playlist_busy,
        }
    }

    fn media_choice(&mut self, media: Media, choice: MediaChoice, ctx: &Context) {
        self.apply_media_action(media, choice, ctx);
    }

    fn playlist_controls(&mut self, ui: &mut Ui) {
        if self.emby_account.is_some() {
            ui.horizontal_wrapped(|ui| {
                let ready = self.catalog.is_some() && !self.playlist_busy;
                if ui
                    .add_enabled(ready, Button::new(tr("Importer un M3U…")))
                    .clicked()
                {
                    self.import_m3u(ui.ctx());
                }
                if let Some(playlist) = &self.playlist
                    && !playlist.id.starts_with("server:")
                {
                    let local =
                        playlist.id.starts_with("mix:") || super::listening::personal(&playlist.id);
                    let listing = self.listing(Slot::PlaylistTracks);
                    let loaded = ready && !listing.loading && !listing.items.is_empty();
                    if ui
                        .add_enabled(loaded, Button::new(tr("Exporter en M3U…")))
                        .clicked()
                    {
                        self.export_m3u(ui.ctx());
                    }
                    if local
                        && ui
                            .add_enabled(
                                loaded && self.server.is_some(),
                                Button::new(tr("Copier sur Emby…")),
                            )
                            .clicked()
                    {
                        self.copy_playlist(ui.ctx());
                    }
                }
            });
        }
        if let Some(error) = &self.sources.mix_error {
            ui.label(error);
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.sources.new_mix)
                        .hint_text(tr("Nouvelle playlist locale"))
                        .desired_width(175.),
                );
                let name = self.sources.new_mix.trim().to_owned();
                if ui
                    .add_enabled(!name.is_empty(), Button::new(tr("Créer")))
                    .clicked()
                {
                    match self.sources.add_to_mix(name, vec![], None) {
                        Ok(()) => self.sources.new_mix.clear(),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if let Some(name) = self
                    .playlist
                    .as_ref()
                    .and_then(|i| i.id.strip_prefix("mix:"))
                    .map(str::to_owned)
                {
                    if ui
                        .menu_button(tr("Supprimer…"), |ui| {
                            ui.button(tr("Confirmer la suppression")).clicked()
                        })
                        .inner
                        == Some(true)
                    {
                        if let Err(e) = self.sources.remove_mix(&name, None) {
                            self.error = Some(e.to_string());
                        } else {
                            self.playlist = None;
                        }
                    }
                    if !self.selection.indices.is_empty()
                        && ui.button(tr("Retirer la sélection")).clicked()
                    {
                        let indices = self
                            .selection
                            .indices
                            .iter()
                            .filter_map(|i| {
                                self.listing(Slot::PlaylistTracks)
                                    .items
                                    .get(*i)?
                                    .playlist_item_id
                                    .as_ref()?
                                    .parse()
                                    .ok()
                            })
                            .collect();
                        if let Err(e) = self.sources.remove_mix(&name, Some(indices)) {
                            self.error = Some(e.to_string());
                        }
                        self.selection.clear();
                    }
                }
            });
        }
        if self.server.is_none() || self.playlist.as_ref().is_some_and(|p| p.id.contains(':')) {
            return;
        }
        ui.add_enabled_ui(self.server.is_some() && !self.playlist_busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add(accent(ui, tr("Créer une playlist"))).clicked() {
                    self.open_playlist_dialog(
                        Dialog::Create {
                            name: String::new(),
                            tracks: Vec::new(),
                        },
                        ui.ctx(),
                    );
                }
                if let Some(playlist) = self.playlist.clone().filter(Item::is_audio) {
                    if playlist.is_editable_playlist() && ui.button(tr("Renommer…")).clicked() {
                        self.open_playlist_dialog(
                            Dialog::Rename {
                                id: playlist.id.clone(),
                                name: playlist.name.clone(),
                            },
                            ui.ctx(),
                        );
                    }
                    if ui
                        .add_enabled(
                            playlist.can_delete != Some(false),
                            Button::new(tr("Supprimer la playlist…")),
                        )
                        .clicked()
                    {
                        self.playlist_dialog = Some(Dialog::Delete {
                            id: playlist.id.clone(),
                            name: playlist.name.clone(),
                            file: !playlist.is_managed_playlist(),
                        });
                    }
                }
            });
        });
    }

    fn show_playlist_dialog(&mut self, ctx: &Context) {
        let Some(dialog) = &mut self.playlist_dialog else {
            return;
        };
        let mut edit = None;
        let mut destination = None;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("edit-emby-playlist")).show(ctx, |ui| {
            let (title, label) = match dialog {
                Dialog::Transfer(transfer) => {
                    let source = self.sources.library_config(self.emby_account.as_deref());
                    destination = transfer_dialog(
                        ui,
                        transfer,
                        source.map(|s| s.name.as_str()),
                        &self.sources,
                        self.server.is_some(),
                        &mut cancel,
                    );
                    return;
                }
                Dialog::Create { .. } => (tr("Créer une playlist"), tr("Créer")),
                Dialog::Rename { .. } => (tr("Renommer la playlist"), tr("Renommer")),
                Dialog::Delete { .. } => (tr("Supprimer cette playlist ?"), tr("Supprimer")),
            };
            ui.label(RichText::new(title).strong());
            let mut submit = false;
            let valid = match dialog {
                Dialog::Transfer(_) => unreachable!(),
                Dialog::Create { name, .. } | Dialog::Rename { name, .. } => {
                    let field = direct_edit(
                        ui,
                        TextEdit::singleline(name).id(egui::Id::new("rumby-playlist-name")).hint_text(tr("Nom de la playlist")),
                        290.0,
                    );
                    submit = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    super::playlist_edit::playlist_name(name).is_ok()
                }
                Dialog::Delete { name, file, .. } => {
                    ui.label(&*name);
                    ui.label(muted(ui, if *file {
                        tr("Emby supprimera aussi le fichier de playlist. Les morceaux restent dans la bibliothèque.")
                    } else {
                        tr("Emby supprimera cette liste. Les morceaux restent dans la bibliothèque.")
                    }));
                    true
                }
            };
            ui.horizontal(|ui| {
                cancel = ui.button(tr("Annuler")).clicked();
                if ui.add_enabled(valid, accent(ui, label)).clicked() || (valid && submit) {
                    edit = Some(match dialog {
                        Dialog::Transfer(_) => unreachable!(),
                        Dialog::Create { name, tracks } => Edit::Create { name: name.clone(), tracks: std::mem::take(tracks) },
                        Dialog::Rename { id, name } => Edit::Rename { id: id.clone(), name: name.clone() },
                        Dialog::Delete { id, .. } => Edit::Delete(id.clone()),
                    });
                }
            });
        });
        if let Some(destination) = destination {
            if let Some(Dialog::Transfer(transfer)) = self.playlist_dialog.take() {
                self.create_from_transfer(transfer, destination, ctx);
            }
        } else if cancel || response.should_close() || edit.is_some() {
            self.playlist_dialog = None;
        }
        if let Some(edit) = edit {
            self.edit_playlist(edit, ctx);
        }
    }

    pub(super) fn folder_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        if !self.editing_connected_account() {
            ui.label(muted(
                ui,
                tr("Connecte le compte Emby pour choisir ses dossiers."),
            ));
            return;
        }

        let picker = &mut self.folder_picker;
        let mut all = picker.draft.is_none();
        if ui
            .checkbox(&mut all, tr("Synchroniser toute la bibliothèque Emby"))
            .changed()
        {
            picker.draft = (!all).then(Default::default);
        }
        let Some(selected) = &mut picker.draft else {
            return;
        };
        ui.label(muted(
            ui,
            tr("Coche une bibliothèque ou un dossier pour inclure tous ses sous-dossiers."),
        ));
        if selected.is_empty() {
            ui.label(muted(
                ui,
                tr("Aucun dossier sélectionné. La bibliothèque Rumby sera vide."),
            ));
        } else {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for (id, name) in selected.iter() {
                    if ui
                        .small_button(format!("{name}  ×"))
                        .on_hover_text(tr("Retirer ce dossier"))
                        .clicked()
                    {
                        remove = Some(id.clone());
                    }
                }
            });
            if let Some(id) = remove {
                selected.remove(&id);
            }
        }

        let mut back = false;
        let mut refresh = false;
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            if !picker.path.is_empty() && back_button(ui, tr("Retour"), false).clicked() {
                back = true;
            }
            if let Some(folder) = picker.path.last() {
                ui.label(RichText::new(&folder.name).strong());
            } else {
                ui.label(RichText::new(tr("Bibliothèques Emby")).strong());
            }
            refresh = ui.small_button(tr("Actualiser")).clicked();
        });
        match &picker.contents {
            None => {
                ui.spinner();
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).color(palette(ui).warning));
            }
            Some(Ok(folders)) if folders.is_empty() => {
                ui.label(muted(ui, tr("Aucun sous-dossier.")));
            }
            Some(Ok(folders)) => {
                let inherited = picker
                    .path
                    .iter()
                    .any(|parent| selected.contains_key(&parent.id));
                for folder in folders {
                    ui.push_id(&folder.id, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("›")
                                .on_hover_text(tr("Ouvrir le dossier"))
                                .clicked()
                            {
                                open = Some(folder.clone());
                            }
                            let mut checked = inherited || selected.contains_key(&folder.id);
                            if ui
                                .add_enabled(
                                    !inherited,
                                    egui::Checkbox::new(&mut checked, &folder.name),
                                )
                                .changed()
                            {
                                if checked {
                                    selected.insert(folder.id.clone(), folder.name.clone());
                                } else {
                                    selected.remove(&folder.id);
                                }
                            }
                            if folder.collection_type.as_deref() == Some("audiobooks") {
                                ui.label(muted(ui, tr("Livres audio")));
                            }
                        })
                    });
                }
            }
        }
        if let Some(folder) = open {
            picker.path.push(folder);
        } else if back {
            picker.path.pop();
        } else if !refresh {
            return;
        }
        self.browse_folders(ctx);
    }

    fn settings_content(&mut self, ui: &mut Ui, ctx: &Context) {
        settings_layout(ui, |ui| {
            use super::i18n::Language;
            let before = self.draft_language;
            settings_card(ui, tr("Langue de l’interface"), |ui| {
                let system = format!(
                    "{} · {}",
                    tr("Langue du système"),
                    Language::System.resolved().name()
                );
                let label = if self.draft_language == Language::System {
                    &system
                } else {
                    self.draft_language.name()
                };
                ComboBox::from_id_salt("interface-language")
                    .width(ui.available_width().min(360.))
                    .height(330.)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft_language, Language::System, &system);
                        ui.separator();
                        for &language in Language::ALL {
                            ui.selectable_value(
                                &mut self.draft_language,
                                language,
                                language.name(),
                            );
                        }
                    });
            });
            if before != self.draft_language {
                self.draft_language.activate();
                ctx.request_repaint();
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            ui.add_space(10.);
            settings_card(ui, tr("Sortie audio"), |ui| self.audio_settings(ui, ctx));
            ui.add_space(10.);
            settings_card(ui, tr("Lecture"), |ui| {
                use crate::audio::{BANDS, Gain};
                ui.checkbox(
                    &mut self.draft_audio.gapless,
                    tr("Lecture sans interruption"),
                );
                let fx = &mut self.draft_audio.effects;
                ui.horizontal_wrapped(|ui| {
                    ui.label("ReplayGain");
                    for (mode, label) in [
                        (Gain::Off, tr("Désactivé")),
                        (Gain::Track, tr("Titre")),
                        (Gain::Album, tr("Album")),
                    ] {
                        ui.selectable_value(&mut fx.gain, mode, label);
                    }
                });
                ui.checkbox(&mut fx.enabled, tr("Égaliseur"));
                if fx.enabled {
                    ui.horizontal_wrapped(|ui| {
                        for (label, bands) in [
                            (tr("Neutre"), [0; 10]),
                            (tr("Basses"), [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
                            (tr("Voix"), [-3, -2, -1, 0, 2, 3, 4, 2, 0, -1]),
                            ("Rock", [4, 3, 1, -1, -2, 0, 2, 3, 4, 3]),
                        ] {
                            if ui.selectable_label(fx.bands == bands, label).clicked() {
                                fx.bands = bands;
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (hz, band) in BANDS.into_iter().zip(&mut fx.bands) {
                            ui.vertical(|ui| {
                                ui.set_width(48.);
                                ui.label(format!("{band:+} dB"));
                                ui.add(
                                    egui::Slider::new(band, -12..=12)
                                        .vertical()
                                        .show_value(false),
                                );
                                ui.small(if hz < 1000 {
                                    format!("{hz} Hz")
                                } else {
                                    format!("{} kHz", hz / 1000)
                                });
                            });
                        }
                    });
                }
            });
            ui.add_space(10.);
            settings_card(ui, tr("Serveur MCP"), |ui| self.mcp_panel(ui, ctx));
        });
    }

    fn audio_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        #[cfg(windows)]
        {
            let previous = self.draft_audio.backend;
            ui.label(tr("Mode de sortie"));
            ComboBox::from_id_salt("audio-backend")
                .width(ui.available_width())
                .selected_text(tr(previous.label()))
                .show_ui(ui, |ui| {
                    for backend in crate::audio::windows::Backend::ALL {
                        ui.selectable_value(
                            &mut self.draft_audio.backend,
                            backend,
                            tr(backend.label()),
                        );
                    }
                });
            if previous != self.draft_audio.backend {
                self.draft_audio.target.clear();
                self.outputs.clear();
                self.output_error = None;
                self.refresh_outputs(ctx);
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let output_label = tr("Périphérique PipeWire");
        #[cfg(any(windows, target_os = "macos"))]
        let output_label = tr("Périphérique audio");
        let default_output = self.default_output_name();
        ui.label(output_label);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 194.).max(230.);
            ComboBox::from_id_salt("audio-device")
                .width(width)
                .truncate()
                .selected_text(self.output_name())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.draft_audio.target,
                        String::new(),
                        default_output,
                    );
                    for (id, name) in &self.outputs {
                        ui.selectable_value(&mut self.draft_audio.target, id.clone(), name);
                    }
                });
            if ui
                .add_sized([176., 32.], Button::new(tr("Actualiser les sorties")))
                .clicked()
            {
                self.refresh_outputs(ctx);
            }
        });
        if let Some(error) = &self.output_error {
            ui.label(RichText::new(error).color(palette(ui).warning));
        }
        ui.add_space(3.);
        let source_frequency = {
            #[cfg(not(windows))]
            {
                tr("Fréquence source")
            }
            #[cfg(windows)]
            {
                if self.draft_audio.backend == crate::audio::windows::Backend::Asio {
                    tr("Bit-perfect PCM · fréquence source")
                } else {
                    tr("Fréquence source")
                }
            }
        };
        use super::playback::OutputRate;
        #[cfg(windows)]
        let automatic_frequency =
            if self.draft_audio.backend == crate::audio::windows::Backend::Wasapi {
                tr("Automatique · fréquence du mixeur Windows")
            } else {
                tr("Automatique · maximum du périphérique")
            };
        ui.label(tr("Fréquence de sortie"));
        ui.horizontal_wrapped(|ui| {
            let width = if cfg!(windows) {
                ui.available_width()
            } else {
                (ui.available_width() * 0.43).max(240.)
            };
            ComboBox::from_id_salt("audio-rate")
                .width(width)
                .selected_text(match self.draft_audio.rate {
                    OutputRate::Fixed(rate) => khz(rate),
                    #[cfg(windows)]
                    OutputRate::Automatic(_) => automatic_frequency.into(),
                    OutputRate::Source => source_frequency.into(),
                })
                .show_ui(ui, |ui| {
                    #[cfg(windows)]
                    ui.selectable_value(
                        &mut self.draft_audio.rate,
                        OutputRate::DEVICE_MAX,
                        automatic_frequency,
                    );
                    ui.selectable_value(
                        &mut self.draft_audio.rate,
                        OutputRate::Source,
                        source_frequency,
                    );
                    for rate in [44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
                        ui.selectable_value(
                            &mut self.draft_audio.rate,
                            OutputRate::Fixed(rate),
                            khz(rate),
                        );
                    }
                });
            #[cfg(not(any(windows, target_os = "macos")))]
            ui.checkbox(
                &mut self.draft_audio.shared,
                tr("Autoriser le rééchantillonnage par PipeWire"),
            );
        });
    }

    fn mcp_panel(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(muted(
            ui,
            tr("Permet à un assistant local de consulter la bibliothèque et de piloter la lecture."),
        ));
        ui.horizontal_wrapped(|ui| {
            let mut enabled = self.mcp_settings.enabled;
            if ui
                .checkbox(&mut enabled, tr("Activer le serveur MCP au démarrage"))
                .changed()
            {
                self.set_mcp_enabled(enabled, ctx);
            }
            if self.mcp_listener.is_some() {
                ui.label(
                    RichText::new(tr("●  Actif"))
                        .strong()
                        .color(palette(ui).highlight),
                );
                ui.monospace("rumby mcp")
                    .on_hover_text(tr("Commande stdio pour la configuration d’un agent"));
            }
        });
        if let Some(error) = &self.mcp_error {
            ui.label(RichText::new(error).color(palette(ui).warning));
            if self.mcp_settings.enabled && ui.button(tr("Relancer le serveur MCP")).clicked() {
                self.set_mcp_enabled(true, ctx);
            }
        }
        ui.add_space(3.);
        let can_export = !matches!(self.mcp_export, McpExportStatus::Choosing);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_export,
                    Button::new(tr("Enregistrer la configuration MCP…")),
                )
                .clicked()
            {
                self.export_mcp(McpExport::Configuration, ctx);
            }
            if ui
                .add_enabled(can_export, Button::new(tr("Télécharger le skill…")))
                .clicked()
            {
                self.export_mcp(McpExport::Skill, ctx);
            }
        });
        match &self.mcp_export {
            McpExportStatus::Idle => {}
            McpExportStatus::Choosing => {
                ui.spinner();
            }
            McpExportStatus::Saved(path) => {
                ui.label(
                    RichText::new(msg!("Enregistré · {}", [], path.display()))
                        .color(palette(ui).highlight),
                );
            }
            McpExportStatus::Failed(error) => {
                ui.label(RichText::new(error).color(palette(ui).warning));
            }
        }
    }
}

pub(super) fn settings_layout(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let inset = ((ui.available_width() - 900.) * 0.5).clamp(8., 120.);
    ui.add_space(10.);
    Frame::new()
        .inner_margin(Margin::symmetric(inset as i8, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(14., 10.);
            ui.spacing_mut().button_padding = Vec2::new(14., 7.);
            ui.spacing_mut().interact_size.y = 32.;
            content(ui);
            ui.add_space(12.);
        });
}

pub(super) fn settings_card(
    ui: &mut Ui,
    title: &str,
    content: impl FnOnce(&mut Ui),
) -> egui::Response {
    let colors = palette(ui);
    surface(colors.panel, 22)
        .corner_radius(12)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(19.).strong());
            ui.add_space(3.);
            content(ui);
        })
        .response
}

enum Pick {
    None,
    All,
    Item(Box<Item>),
    Play(Box<Item>),
    Media(Media, MediaChoice),
    More,
}

fn matching_names<'a>(
    items: &'a [Item],
    filter: &str,
    order: Option<&'a [usize]>,
) -> Option<impl Iterator<Item = usize> + 'a> {
    let filter = filter.trim().to_lowercase();
    (!filter.is_empty()).then(|| {
        let count = order.map_or(items.len(), <[usize]>::len);
        (0..count)
            .map(move |index| order.map_or(index, |indices| indices[index]))
            .filter(move |&index| items[index].name.to_lowercase().contains(&filter))
    })
}

#[allow(clippy::too_many_arguments)]
fn nav_list(
    ui: &mut Ui,
    slot: Slot,
    all: &str,
    list: &Listing,
    selected: Option<&Item>,
    filter: &str,
    playlists: PlaylistTargets<'_>,
    mut selection: Option<&mut super::Selection>,
) -> Pick {
    let mut pick = Pick::None;
    if navigation_row(ui, all, selected.is_none(), true).clicked() {
        pick = Pick::All;
        if let Some(selection) = &mut selection {
            selection.clear();
        }
    }
    if let Some(selection) = &mut selection {
        selection.enter(egui::Id::new((
            "album-navigation",
            filter,
            list.reset_version,
        )));
    }
    let matched =
        matching_names(&list.items, filter, None).map(|matches| matches.collect::<Vec<_>>());
    let count = matched.as_ref().map_or(list.items.len(), Vec::len);
    let tail = list.more || list.loading || list.error.is_some();
    ScrollArea::vertical()
        .id_salt((slot as usize, filter))
        .max_height(ui.available_height().max(0.0))
        .auto_shrink([false, false])
        .show_rows(ui, NAV_ROW, count + usize::from(tail), |ui, rows| {
            for index in rows {
                if index < count {
                    let index = matched.as_ref().map_or(index, |indices| indices[index]);
                    let item = &list.items[index];
                    let active = selected.is_some_and(|selected| item.id == selected.id)
                        || selection
                            .as_ref()
                            .is_some_and(|selection| selection.indices.contains(&index));
                    let response = ui
                        .push_id(&item.id, |ui| navigation_row(ui, &item.name, active, false))
                        .inner;
                    if let Some(choice) = media_context_menu(&response, playlists, true) {
                        let media = if let Some(selection) = &mut selection {
                            selection.context(index);
                            Media::Many(
                                selection
                                    .ordered(matched.as_deref())
                                    .into_iter()
                                    .map(|index| Media::Album(list.items[index].id.clone()))
                                    .collect(),
                            )
                        } else {
                            match slot {
                                Slot::Artists => Media::Artist(item.id.clone()),
                                Slot::Albums => Media::Album(item.id.clone()),
                                Slot::Playlists => Media::Playlist(item.id.clone()),
                                _ => unreachable!(),
                            }
                        };
                        pick = Pick::Media(media, choice);
                    } else if response.secondary_clicked()
                        && let Some(selection) = &mut selection
                    {
                        selection.context(index);
                    } else if slot == Slot::Playlists && response.double_clicked() {
                        pick = Pick::Play(Box::new(item.clone()));
                    } else if response.clicked() {
                        if let Some(selection) = &mut selection {
                            let modifiers = ui.input(|input| input.modifiers);
                            if modifiers.command || modifiers.ctrl || modifiers.shift {
                                selection.click(index, matched.as_deref(), modifiers);
                                continue;
                            }
                            selection.clear();
                        }
                        pick = Pick::Item(Box::new(item.clone()));
                    }
                } else if list.loading {
                    ui.spinner();
                } else if ui
                    .button(if list.error.is_some() {
                        tr("Réessayer")
                    } else {
                        tr("Afficher plus")
                    })
                    .clicked()
                {
                    pick = Pick::More;
                }
            }
        });
    pick
}

fn facet_list<T: Clone + PartialEq>(
    ui: &mut Ui,
    id: &str,
    all: &str,
    items: &[T],
    selected: Option<&T>,
    name: impl Fn(&T) -> String,
) -> Option<Option<T>> {
    let mut choice = navigation_row(ui, all, selected.is_none(), true)
        .clicked()
        .then_some(None);
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(ui.available_height().max(0.0))
        .auto_shrink([false, false])
        .show_rows(ui, NAV_ROW, items.len(), |ui, rows| {
            for index in rows {
                let item = &items[index];
                if navigation_row(ui, &name(item), selected == Some(item), false).clicked() {
                    choice = Some(Some(item.clone()));
                }
            }
        });
    choice
}

fn quality_list(
    ui: &mut Ui,
    options: &[QualityFilter],
    selected: Option<&QualityFilter>,
) -> Option<Option<QualityFilter>> {
    if options.is_empty() && selected.is_none() {
        return None;
    }
    facet_list(
        ui,
        "quality",
        tr("Toutes les qualités"),
        options,
        selected,
        |quality| quality.label(),
    )
}

fn accordion_header(ui: &mut Ui, title: &str, open: bool, height: f32) -> egui::Response {
    let colors = palette(ui);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height - ui.spacing().item_spacing.y),
        egui::Sense::click(),
    );
    let paint = ui.painter();
    paint.rect_filled(
        rect,
        0.0,
        if response.hovered() {
            colors.hover
        } else {
            colors.control
        },
    );
    paint.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, colors.border),
    );
    let p = rect.left_center() + egui::vec2(11.0, 0.0);
    let points = if open {
        vec![
            p + egui::vec2(-3.0, -1.0),
            p + egui::vec2(0.0, 2.0),
            p + egui::vec2(3.0, -1.0),
        ]
    } else {
        vec![
            p + egui::vec2(-1.0, -3.0),
            p + egui::vec2(2.0, 0.0),
            p + egui::vec2(-1.0, 3.0),
        ]
    };
    paint.add(egui::Shape::line(
        points,
        Stroke::new(1.6_f32, colors.highlight),
    ));
    paint.text(
        p + egui::vec2(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::TextStyle::Body.resolve(ui.style()),
        colors.text,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, ui.is_enabled(), title)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TileClick {
    Preview,
    WaitForDoubleClick,
    Open,
}

fn tile_click(response: &egui::Response, art: egui::Rect, has_image: bool) -> Option<TileClick> {
    if !response.clicked() {
        return None;
    }
    if has_image
        && response
            .interact_pointer_pos()
            .is_some_and(|position| art.contains(position))
    {
        if response.double_clicked() {
            Some(TileClick::Preview)
        } else {
            Some(TileClick::WaitForDoubleClick)
        }
    } else {
        Some(TileClick::Open)
    }
}

fn playing_split(
    ui: &mut Ui,
    fraction: &mut Option<f32>,
    metadata_height: f32,
) -> (egui::Rect, egui::Rect) {
    const HANDLE: f32 = 10.0;
    let (bounds, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    let handle_height = HANDLE.min(bounds.height());
    let available = bounds.height() - handle_height;
    let min = 104.0_f32.min(available / 2.0);
    let max = available - 96.0_f32.min(available / 2.0);
    let mut height = fraction
        .map(|ratio| ratio * available)
        .unwrap_or_else(|| bounds.width() + metadata_height)
        .clamp(min, max);

    let handle = |height| {
        egui::Rect::from_min_size(
            bounds.min + egui::vec2(0.0, height),
            egui::vec2(bounds.width(), handle_height),
        )
    };
    let response = ui
        .interact(
            handle(height),
            ui.id().with("cover-lyrics-divider"),
            egui::Sense::drag(),
        )
        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(tr("Glisser pour redimensionner la pochette et les paroles"));
    if available > 0.0
        && (response.dragged() || response.drag_stopped())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let new_height = (pointer.y - bounds.top() - handle_height / 2.0).clamp(min, max);
        if (new_height - height).abs() > 0.5 {
            height = new_height;
            *fraction = Some(height / available);
        }
    }

    let divider = handle(height);
    let colors = palette(ui);
    let y = divider.center().y;
    ui.painter()
        .hline(divider.x_range(), y, Stroke::new(1.0_f32, colors.border));
    let grip = divider.center().x;
    let grip_color = if response.hovered() || response.dragged() {
        colors.highlight
    } else {
        colors.muted
    };
    ui.painter().hline(
        grip - 12.0..=grip + 12.0,
        y,
        Stroke::new(2.0_f32, grip_color),
    );

    (
        egui::Rect::from_min_max(bounds.min, divider.right_top()),
        egui::Rect::from_min_max(divider.left_bottom(), bounds.max),
    )
}

fn artist_overview(ui: &mut Ui, id: egui::Id, overview: &str) {
    let available = ui.available_height();
    let min = 48.0;
    let max = (available - 128.0).max(min);
    let text_height = ui
        .painter()
        .layout(
            overview.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            palette(ui).text,
            ui.available_width(),
        )
        .size()
        .y;
    Panel::top("artist-overview")
        .resizable(true)
        .show_separator_line(true)
        .size_range(min..=max)
        .default_size(text_height.min(available * 0.48).clamp(min, max))
        .frame(Frame::NONE)
        .show_inside(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(overview);
                });
        });
    ui.add_space(4.0);
}

fn item_tile(
    ui: &mut Ui,
    item: &Item,
    texture: Option<&egui::TextureHandle>,
    width: f32,
    year: bool,
    selected: bool,
) -> (egui::Response, egui::Rect) {
    let colors = palette(ui);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, width + 44.0), egui::Sense::click());
    let paint = ui.painter_at(rect);
    let art = egui::Rect::from_min_size(rect.min, Vec2::splat(width));
    paint.rect_filled(
        rect,
        5.0,
        if selected {
            colors.selection
        } else if response.hovered() {
            colors.control
        } else {
            colors.panel
        },
    );
    if let Some(texture) = texture {
        paint_fit(ui, art, texture);
    } else {
        paint.circle_stroke(
            art.center(),
            width * 0.28,
            Stroke::new(1.0_f32, colors.border),
        );
        paint.circle_stroke(
            art.center(),
            width * 0.20,
            Stroke::new(1.0_f32, colors.border),
        );
        paint.circle_filled(art.center(), width * 0.035, colors.accent);
    }
    let caption = egui::Rect::from_min_max(
        art.left_bottom() + egui::vec2(6.0, 4.0),
        rect.max - egui::vec2(6.0, 4.0),
    );
    let mut label = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(caption)
            .layout(Layout::top_down(Align::Min)),
    );
    label.add(
        Label::new(RichText::new(&item.name).strong())
            .truncate()
            .selectable(false),
    );
    if year {
        label.add(
            Label::new(muted(
                ui,
                item.year()
                    .map_or(tr("Année inconnue").into(), |year| year.to_string()),
            ))
            .selectable(false),
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &item.name)
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if texture.is_some()
        && ui
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|position| art.contains(position))
    {
        response.on_hover_text(tr("Double-clic pour agrandir"))
    } else {
        response.on_hover_text(&item.name)
    };
    (response, art)
}

const NAV_ROW: f32 = 20.0;
const TRACK_ROW: f32 = 24.0;

fn navigation_row(ui: &mut Ui, label: &str, selected: bool, reset: bool) -> egui::Response {
    let colors = palette(ui);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), NAV_ROW),
        egui::Sense::click(),
    );
    let paint = ui.painter_at(rect);
    if !reset && selected {
        paint.rect_filled(rect, 0.0, colors.selection);
    } else if response.hovered() {
        paint.rect_filled(rect, 0.0, colors.control);
    }
    if reset && selected {
        paint.circle_filled(rect.left_center() + egui::vec2(6.0, 0.0), 2.0, colors.link);
    }
    let color = if reset {
        colors.muted
    } else if selected {
        colors.link
    } else {
        colors.text
    };
    let text = paint.layout_no_wrap(
        label.into(),
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    let padding = if reset { 13.0 } else { 7.0 };
    paint.galley(
        egui::pos2(rect.left() + padding, rect.center().y - text.size().y * 0.5),
        text,
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::SelectableLabel, ui.is_enabled(), label)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

#[derive(Clone, Copy, Default)]
struct PlaylistTargets<'a> {
    items: &'a [Item],
    can_create: bool,
}

impl<'a> PlaylistTargets<'a> {
    fn new(items: &'a [Item], enabled: bool) -> Self {
        Self {
            items,
            can_create: enabled,
        }
    }
}

fn media_menu(
    ui: &mut Ui,
    playlists: PlaylistTargets<'_>,
    allow_playlist: bool,
    allow_queue: bool,
) -> Option<MediaChoice> {
    if allow_queue && ui.button(tr("Mettre en file d’attente")).clicked() {
        ui.close();
        return Some(MediaChoice::Enqueue);
    }
    if playlists
        .items
        .iter()
        .any(|i| i.id == super::listening::FAVORITES)
        && ui.button(tr("Ajouter aux favoris")).clicked()
    {
        ui.close();
        return Some(MediaChoice::Playlist(super::listening::FAVORITES.into()));
    }
    if playlists.items.iter().any(|i| i.id.starts_with("mix:")) {
        let choice = ui
            .menu_button(tr("Ajouter à une playlist locale"), |ui| {
                playlists
                    .items
                    .iter()
                    .filter(|i| i.id.starts_with("mix:"))
                    .find_map(|i| {
                        ui.button(&i.name)
                            .clicked()
                            .then(|| MediaChoice::Playlist(i.id.clone()))
                    })
            })
            .inner
            .flatten();
        if choice.is_some() {
            ui.close();
            return choice;
        }
    }
    if allow_playlist
        && playlists.can_create
        && ui.button(tr("Ajouter à une nouvelle playlist…")).clicked()
    {
        ui.close();
        return Some(MediaChoice::Create);
    }
    if allow_playlist
        && playlists.can_create
        && playlists.items.iter().any(Item::is_editable_playlist)
    {
        let choice = ui
            .menu_button(tr("Ajouter à une playlist"), |ui| {
                ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        playlists
                            .items
                            .iter()
                            .filter(|item| item.is_editable_playlist())
                            .find_map(|playlist| {
                                ui.push_id(&playlist.id, |ui| ui.button(&playlist.name).clicked())
                                    .inner
                                    .then(|| MediaChoice::Playlist(playlist.id.clone()))
                            })
                    })
                    .inner
            })
            .inner
            .flatten();
        if choice.is_some() {
            ui.close();
            return choice;
        }
    }
    None
}

fn media_context_menu(
    response: &egui::Response,
    playlists: PlaylistTargets<'_>,
    allow_playlist: bool,
) -> Option<MediaChoice> {
    let mut choice = None;
    response.context_menu(|ui| {
        choice = media_menu(ui, playlists, allow_playlist, true);
    });
    choice
}

#[derive(Clone, Copy, Default)]
struct RowMenu<'a> {
    playlists: PlaylistTargets<'a>,
    queue: bool,
    edit_playlist: bool,
    favorites: bool,
    batch: bool,
    batch_can_add: bool,
}

enum RowOperation {
    Select,
    Context,
    Play,
    Remove,
    Up,
    Down,
    Artist,
    Album,
    Media(MediaChoice),
    ArtistMenu(MediaChoice),
    AlbumMenu(MediaChoice),
    PlaylistEntry(Option<i8>),
}
fn column_heading(
    ui: &mut Ui,
    width: f32,
    column: TrackColumn,
    order: Option<TrackOrder>,
) -> egui::Response {
    let active = order.filter(|order| order.column == column);
    let suffix = active.map_or("", |order| if order.descending { " v" } else { " ^" });
    let label = column.label();
    let heading = match column {
        TrackColumn::Position => "Pos.",
        TrackColumn::TrackNumber => tr("Piste"),
        TrackColumn::DiscNumber => tr("Disque"),
        _ => label,
    };
    let text = RichText::new(format!("{}{suffix}", heading.to_uppercase()))
        .small()
        .color(if active.is_some() {
            palette(ui).highlight
        } else {
            palette(ui).muted
        });
    let size = Vec2::new(width, 19.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    cell.add(Label::new(text).truncate().selectable(false));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response
        .on_hover_cursor(if order.is_some() {
            egui::CursorIcon::PointingHand
        } else {
            egui::CursorIcon::Default
        })
        .on_hover_text(if order.is_some() {
            msg!(
                "Trier par {label} · Clic droit pour choisir les colonnes",
                [label]
            )
        } else {
            tr("Clic droit pour choisir les colonnes").into()
        })
}

const HANDLE_WIDTH: f32 = 8.0;

fn center_track_row(ui: &Ui, first_row: usize, target: usize) {
    // show_rows positions the child UI at the first virtual row it renders.
    let row_step = TRACK_ROW + ui.spacing().item_spacing.y;
    let y = ui.max_rect().top() + (target as f32 - first_row as f32) * row_step;
    let rect = egui::Rect::from_min_size(
        egui::pos2(ui.max_rect().left(), y),
        egui::vec2(0.0, TRACK_ROW),
    );
    ui.scroll_to_rect(rect, Some(Align::Center));
}

struct ColumnWidth {
    field: TrackColumn,
    weight: f32,
    width: f32,
}

struct TrackTable {
    columns: Vec<ColumnWidth>,
    space: f32,
    total_weight: f32,
}

impl TrackTable {
    fn new(ui: &Ui, layout: &Columns) -> Self {
        let dimensions: Vec<_> = layout.columns().collect();
        let total_weight: f32 = dimensions.iter().map(|(_, weight)| weight).sum();
        let gaps =
            (dimensions.len() - 1) as f32 * (HANDLE_WIDTH + 2.0 * ui.spacing().item_spacing.x);
        let space = (ui.available_width() - gaps).max(1.0);
        let columns = dimensions
            .into_iter()
            .map(|(field, weight)| ColumnWidth {
                field,
                weight,
                width: space * (weight / total_weight),
            })
            .collect();
        Self {
            columns,
            space,
            total_weight,
        }
    }

    fn header(&self, ui: &mut Ui, layout: &Columns, sortable: bool) -> Option<Columns> {
        let mut changed = None;
        ui.horizontal(|ui| {
            for (index, column) in self.columns.iter().enumerate() {
                let heading = ui
                    .push_id(column.field as u8, |ui| {
                        column_heading(
                            ui,
                            column.width,
                            column.field,
                            sortable.then_some(layout.order),
                        )
                    })
                    .inner;
                if sortable && heading.clicked() {
                    changed
                        .get_or_insert_with(|| layout.clone())
                        .order
                        .click(column.field);
                }
                heading.context_menu(|ui| {
                    for field in TrackColumn::ALL {
                        if !sortable
                            && !matches!(
                                field,
                                TrackColumn::Position
                                    | TrackColumn::Title
                                    | TrackColumn::Artist
                                    | TrackColumn::Album
                                    | TrackColumn::Duration
                            )
                        {
                            continue;
                        }
                        let mut visible = layout.visible(field);
                        if ui.checkbox(&mut visible, field.label()).changed() {
                            changed.get_or_insert_with(|| layout.clone()).toggle(field);
                        }
                    }
                });
                if let Some(next) = self.columns.get(index + 1) {
                    let (rect, handle) =
                        ui.allocate_exact_size(Vec2::new(HANDLE_WIDTH, 20.0), egui::Sense::drag());
                    let handle = handle
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                        .on_hover_text(tr("Glisser pour redimensionner la colonne"));
                    let line = if handle.hovered() || handle.dragged() {
                        palette(ui).highlight
                    } else {
                        palette(ui).border
                    };
                    ui.painter()
                        .vline(rect.center().x, rect.y_range(), Stroke::new(1.0_f32, line));
                    if handle.dragged() {
                        let dx = ui.input(|input| input.pointer.delta().x);
                        if dx != 0.0 {
                            let scale = self.total_weight / self.space;
                            let total = column.weight + next.weight;
                            let minimum = (14.0 * scale).min(total / 2.0);
                            let width =
                                (column.weight + dx * scale).clamp(minimum, total - minimum);
                            changed
                                .get_or_insert_with(|| layout.clone())
                                .resize([(column.field, width), (next.field, total - width)]);
                        }
                    }
                }
            }
        });
        ui.separator();
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        ui: &mut Ui,
        row_index: usize,
        item_index: usize,
        track: &Track,
        metadata: Option<&Item>,
        current: bool,
        selected: bool,
        menu: RowMenu<'_>,
    ) -> Option<RowOperation> {
        let colors = palette(ui);
        ui.push_id(("track-row", item_index), |ui| {
            let (rect, response) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), TRACK_ROW),
                egui::Sense::click(),
            );
            let fill = if selected {
                colors.selection
            } else if response.hovered() {
                colors.control
            } else if row_index.is_multiple_of(2) {
                colors.panel
            } else {
                colors.background
            };
            ui.painter().rect_filled(rect, 3.0, fill);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    &track.title,
                )
            });
            let modifiers = ui.input(|input| input.modifiers);
            let extending = modifiers.shift || modifiers.command || modifiers.ctrl;
            let mut context = response.clone();
            let mut action = if response.double_clicked() && !extending {
                Some(RowOperation::Play)
            } else if response.clicked() {
                Some(RowOperation::Select)
            } else {
                None
            };
            let mut cells = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            for (position, column) in self.columns.iter().enumerate() {
                if position > 0 {
                    cells.allocate_exact_size(
                        Vec2::new(HANDLE_WIDTH, TRACK_ROW),
                        egui::Sense::hover(),
                    );
                }
                if matches!(column.field, TrackColumn::Artist | TrackColumn::Album) {
                    let artist = column.field == TrackColumn::Artist;
                    let (label, linked, group, menu_action) = if artist {
                        (
                            &track.artist,
                            !track.artist.is_empty(),
                            track.artist_id.is_some(),
                            RowOperation::Artist,
                        )
                    } else {
                        (
                            &track.album,
                            track.album_id.is_some(),
                            track.album_id.is_some(),
                            RowOperation::Album,
                        )
                    };
                    let link = link_cell(&mut cells, column.width, label, linked);
                    if link.clicked() {
                        action = Some(if extending {
                            RowOperation::Select
                        } else {
                            menu_action
                        });
                    }
                    if menu.batch {
                        context |= link;
                    } else if group
                        && let Some(choice) = media_context_menu(&link, menu.playlists, true)
                    {
                        action = Some(if artist {
                            RowOperation::ArtistMenu(choice)
                        } else {
                            RowOperation::AlbumMenu(choice)
                        });
                    }
                    continue;
                }
                let text = match column.field {
                    TrackColumn::Position => muted(ui, (item_index + 1).to_string()),
                    TrackColumn::TrackNumber => muted(
                        ui,
                        format_number(metadata.and_then(|item| item.index_number)),
                    ),
                    TrackColumn::DiscNumber => muted(
                        ui,
                        format_number(metadata.and_then(|item| item.parent_index_number)),
                    ),
                    TrackColumn::Title => RichText::new(&track.title).strong().color(if current {
                        colors.highlight
                    } else {
                        colors.text
                    }),
                    TrackColumn::Genre => muted(
                        ui,
                        metadata
                            .and_then(|item| item.genres.as_ref())
                            .filter(|genres| !genres.is_empty())
                            .map_or_else(|| "–".into(), |genres| genres.join(" · ")),
                    ),
                    TrackColumn::Year => muted(ui, format_number(metadata.and_then(Item::year))),
                    TrackColumn::Duration => muted(
                        ui,
                        if track.duration > 0.0 {
                            time(track.duration)
                        } else {
                            "–".into()
                        },
                    ),
                    TrackColumn::Artist | TrackColumn::Album => unreachable!(),
                };
                table_cell(
                    &mut cells,
                    [column.width, TRACK_ROW],
                    text,
                    egui::Sense::hover(),
                );
            }
            if context.secondary_clicked() {
                action = Some(RowOperation::Context);
            }
            context.context_menu(|ui| {
                if !menu.batch && ui.button(tr("Lire")).clicked() {
                    action = Some(RowOperation::Play);
                    ui.close();
                }
                if let Some(choice) = media_menu(
                    ui,
                    menu.playlists,
                    matches!(track.source, TrackSource::Emby(_))
                        || (menu.batch && menu.batch_can_add),
                    !menu.queue,
                ) {
                    action = Some(RowOperation::Media(choice));
                }
                if menu.queue {
                    for (label, operation) in [
                        (tr("Remonter"), RowOperation::Up),
                        (tr("Descendre"), RowOperation::Down),
                        (
                            if menu.batch {
                                tr("Retirer la sélection de la file")
                            } else {
                                tr("Retirer de la file")
                            },
                            RowOperation::Remove,
                        ),
                    ] {
                        if (!menu.batch
                            || matches!(
                                operation,
                                RowOperation::Remove | RowOperation::PlaylistEntry(None)
                            ))
                            && ui.button(label).clicked()
                        {
                            action = Some(operation);
                            ui.close();
                        }
                    }
                } else if menu.favorites {
                    ui.separator();
                    if ui.button(tr("Retirer des favoris")).clicked() {
                        action = Some(RowOperation::PlaylistEntry(None));
                        ui.close();
                    }
                } else if menu.edit_playlist && (menu.batch || track.playlist_item_id.is_some()) {
                    ui.separator();
                    for (label, operation) in [
                        (
                            tr("Remonter dans la playlist"),
                            RowOperation::PlaylistEntry(Some(-1)),
                        ),
                        (
                            tr("Descendre dans la playlist"),
                            RowOperation::PlaylistEntry(Some(1)),
                        ),
                        (
                            if menu.batch {
                                tr("Retirer la sélection de la playlist")
                            } else {
                                tr("Retirer de la playlist")
                            },
                            RowOperation::PlaylistEntry(None),
                        ),
                    ] {
                        if (!menu.batch
                            || matches!(
                                operation,
                                RowOperation::Remove | RowOperation::PlaylistEntry(None)
                            ))
                            && ui.button(label).clicked()
                        {
                            action = Some(operation);
                            ui.close();
                        }
                    }
                }
            });

            action
        })
        .inner
    }
}

fn format_number(value: Option<u32>) -> String {
    value.map_or_else(|| "–".into(), |number| number.to_string())
}

fn link_cell(ui: &mut Ui, width: f32, text: &str, enabled: bool) -> egui::Response {
    if enabled {
        let text = RichText::new(text).color(palette(ui).link);
        table_cell(ui, [width, TRACK_ROW], text, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        let text = muted(ui, text);
        table_cell(ui, [width, TRACK_ROW], text, egui::Sense::hover())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::columns::TableLayouts;
    use crate::desktop::meters::VuMeters;

    fn theme(ctx: &Context) {
        appearance::apply(ctx, appearance::Palette::RUMBY);
    }

    #[test]
    fn selection_uses_display_order_and_tracks_queue_positions_after_playback() {
        let mut selection = super::super::Selection::default();
        let order = Some([3, 5, 1, 0].as_slice());
        selection.click(3, order, egui::Modifiers::NONE);
        selection.click(1, order, egui::Modifiers::SHIFT);
        assert_eq!(selection.ordered(order), [3, 5, 1]);
        selection.click(5, order, egui::Modifiers::CTRL);
        selection.context(1);
        assert_eq!(selection.ordered(order), [3, 1]);
        selection.context(0);
        assert_eq!(selection.ordered(order), [0]);

        selection.click(2, None, egui::Modifiers::SHIFT);
        selection.pop_front();
        assert_eq!(selection.ordered(None), [0, 1]);
    }

    #[test]
    fn player_keys_ignore_typing_modifiers_and_auto_repeat() {
        use egui::{Key, Modifiers};
        let ctx = Context::default();
        let press = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let keys = [Key::Space, Key::PageUp, Key::PageDown, Key::F, Key::K];
        let mut events = keys.map(|key| press(key, Modifiers::NONE)).to_vec();
        events.push(press(Key::K, Modifiers::NONE));
        events.push(press(Key::F, Modifiers::CTRL));
        let mut search = String::new();
        let _ = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                assert_eq!(player_keys(&ctx), keys);
                assert!(ctx.input(|input| input.events.len() == 1 && input.key_pressed(Key::F)));
                ui.text_edit_singleline(&mut search).request_focus();
            },
        );
        let input = egui::RawInput {
            events: vec![
                press(Key::K, Modifiers::NONE),
                egui::Event::Text("k".into()),
            ],
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            assert!(player_keys(&ctx).is_empty());
            assert!(ctx.input(|input| input.key_pressed(Key::K)));
            ui.text_edit_singleline(&mut search);
        });
        assert_eq!(search, "k");
    }

    #[test]
    fn delete_shortcut_respects_text_input_focus() {
        let ctx = Context::default();
        let mut search = String::new();
        let mut render = |events, focus_text| {
            let mut remove = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let search = ui.text_edit_singleline(&mut search);
                    if focus_text {
                        search.request_focus();
                    } else {
                        search.surrender_focus();
                    }
                    remove = delete_pressed(ui);
                },
            );
            remove
        };
        let delete = |pressed| egui::Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        render(Vec::new(), true);
        assert!(!render(vec![delete(true)], true));
        render(vec![delete(false)], false);
        assert!(render(vec![delete(true)], false));
    }

    #[test]
    fn quality_filters_are_directly_selectable_in_one_list() {
        let ctx = Context::default();
        theme(&ctx);
        let items: Vec<Item> = serde_json::from_value(serde_json::json!([
            {"Id": "mp3", "Name": "MP3", "Container": "mp3", "Bitrate": 192_000},
            {"Id": "flac", "Name": "FLAC", "Container": "flac",
             "MediaStreams": [{"Type": "Audio", "BitDepth": 24, "SampleRate": 96_000}]},
            {"Id": "wma", "Name": "WMA", "AudioCodec": "wmalossless",
             "MediaStreams": [{"Type": "Audio", "BitDepth": 16, "SampleRate": 44_100}]},
            {"Id": "other", "Name": "Other", "Container": "dsf"}
        ]))
        .unwrap();
        let options = QualityFilter::options(&items);
        let render = |selected, events| {
            let mut choice = None;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(200.0, 560.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    choice = quality_list(ui, &options, selected);
                },
            );
            (output, choice)
        };
        let (output, _) = render(None, vec![]);
        let rows: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                egui::Shape::Text(text) => {
                    assert!(
                        text.pos.x + text.galley.size().x <= entry.clip_rect.right(),
                        "{} dépasse la largeur de la colonne ({} > {})",
                        text.galley.text(),
                        text.pos.x + text.galley.size().x,
                        entry.clip_rect.right(),
                    );
                    Some((text.galley.text(), text.pos))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            rows.iter().map(|row| row.0).collect::<Vec<_>>(),
            [
                "Toutes les qualités",
                "MP3",
                "MP3 · Moyen · 140–260 kb/s",
                "FLAC",
                "FLAC 96 kHz",
                "FLAC 24 bits",
                "FLAC 24 bits · 96 kHz",
                "WMA Lossless",
                "WMA Lossless 44,1 kHz",
                "WMA Lossless 16 bits",
                "WMA Lossless 16 bits · 44,1 kHz",
                "Autres formats",
            ]
        );
        for (_, position) in &rows[1..] {
            assert_eq!(position.x, rows[1].1.x);
        }
        assert!(rows.windows(2).all(|pair| pair[0].1.y < pair[1].1.y));

        let click_row = |selected, row: usize| {
            let point = rows[row].1 + egui::vec2(10.0, 5.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(
                selected,
                vec![egui::Event::PointerMoved(point), button(true)],
            );
            render(selected, vec![button(false)]).1
        };
        let row = rows
            .iter()
            .position(|row| row.0 == "FLAC 24 bits · 96 kHz")
            .unwrap();
        let combined_flac = &options[row - 1];
        assert!(click_row(None, row) == Some(Some(*combined_flac)));
        assert!(click_row(Some(combined_flac), 0) == Some(None));
    }

    #[test]
    fn timeline_aligns_the_duration_and_seeks_through_the_waveform() {
        let ctx = Context::default();
        theme(&ctx);
        let render = |width, duration, position: &mut f64, events| {
            let mut slider = egui::Rect::NOTHING;
            let mut right = 0.0;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(width, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    Panel::bottom("test-playback")
                        .resizable(false)
                        .frame(surface(appearance::Palette::RUMBY.panel, PLAYBACK_PADDING))
                        .show_inside(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().interact_size.y = 38.0;
                                ui.add_space(280.0);
                                VuMeters::default().show(ui);
                                right = ui.available_rect_before_wrap().right();
                                slider =
                                    timeline(ui, position, duration, true, &[0.5, 1.0, 0.75]).rect;
                            });
                        });
                },
            );
            (output, slider, right)
        };
        render(980.0, 268.0, &mut 0.0, vec![]);
        for (width, duration) in [(980.0, 268.0), (1250.0, 12_345.0)] {
            let mut position = duration * 0.38;
            let (output, slider, right) = render(width, duration, &mut position, vec![]);
            let faces: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Mesh(mesh) if mesh.vertices.len() == 6 => {
                        let bounds = mesh.calc_bounds();
                        assert!(item.clip_rect.contains_rect(bounds));
                        assert_eq!(bounds.height(), 46.0);
                        Some(bounds)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(faces.len(), 2);
            assert!(faces[0].right() < faces[1].left() && faces[1].right() < slider.left());
            let total = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(text) if text.galley.text() == time(duration) => Some(text),
                    _ => None,
                })
                .expect("durée totale affichée");
            assert!((total.pos.x + total.galley.size().x - right).abs() <= 1.0);
            assert!((total.pos.y + total.galley.size().y / 2.0 - slider.center().y).abs() <= 1.0);
            let heights: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::LineSegment { points, stroke }
                        if stroke.color == appearance::Palette::RUMBY.waveform =>
                    {
                        assert!(points.iter().all(|&point| item.clip_rect.contains(point)));
                        Some(points[1].y - points[0].y)
                    }
                    _ => None,
                })
                .collect();
            let full_height = slider.height() + 13.0;
            assert_eq!(heights.len(), 3);
            for (height, ratio) in heights.into_iter().zip([0.5, 1.0, 0.75]) {
                assert!((height - full_height * ratio).abs() < 0.01);
            }
            assert!(output.shapes.iter().any(|item| matches!(
                &item.shape,
                egui::Shape::LineSegment { points, .. }
                    if points[0].y == slider.top() - 6.5
                        && points[1].y == slider.bottom() + 6.5
                        && item.clip_rect.contains(points[0])
                        && item.clip_rect.contains(points[1])
            )));
            assert!(output.shapes.iter().any(|item| matches!(
                &item.shape,
                egui::Shape::Rect(rail) if rail.fill == appearance::Palette::RUMBY.accent && rail.rect.height() == 2.0
            )));

            let point = slider.center_top() + Vec2::new(0.0, 4.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(
                width,
                duration,
                &mut position,
                vec![egui::Event::PointerMoved(point), button(true)],
            );
            render(width, duration, &mut position, vec![button(false)]);
            assert!((position / duration - 0.5).abs() < 0.001);
        }
    }

    #[test]
    fn search_clear_button_matches_the_field_and_clears_applied_queries() {
        let ctx = Context::default();
        theme(&ctx);
        let render = |text: &mut String, events| {
            let mut rects = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            let mut cleared = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let (input, did_clear) =
                        search_field(ui, text, "fixture-search", "Rechercher", 250.0, true);
                    let button = ui.ctx().read_response(input.id.with("clear")).unwrap();
                    rects = (input.rect, button.rect);
                    cleared = did_clear;
                },
            );
            (rects, cleared)
        };
        for (size, mut query) in [(13.0, "Jazz".to_owned()), (20.0, String::new())] {
            ctx.global_style_mut(|style| {
                style
                    .text_styles
                    .get_mut(&egui::TextStyle::Body)
                    .unwrap()
                    .size = size;
            });
            let ((input, button), _) = render(&mut query, Vec::new());
            assert_eq!(input.right(), button.left());
            assert_eq!(input.top(), button.top());
            assert_eq!(input.bottom(), button.bottom());
            let point = button.center();
            let click = |pressed| egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(
                &mut query,
                vec![egui::Event::PointerMoved(point), click(true)],
            );
            assert!(render(&mut query, vec![click(false)]).1);
            assert!(query.is_empty());
        }
    }

    #[test]
    fn library_header_keeps_navigation_and_view_controls_on_the_same_row() {
        let ctx = Context::default();
        theme(&ctx);
        let render = |width, page, events| {
            let mut selected = None;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 140.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    selected = ui.horizontal(|ui| library_header(ui, page)).inner;
                },
            );
            (output, selected)
        };
        let bounds = |output: &egui::FullOutput, label| {
            output.shapes.iter().find_map(|entry| match &entry.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
        };
        let (output, _) = render(620.0, LibraryPage::ArtistAlbum, vec![]);
        let positions =
            [BACK_TO_LIBRARY, BACK_TO_ARTIST].map(|label| bounds(&output, label).unwrap());
        assert!(positions[0].right() < positions[1].left());
        assert!((positions[0].center().y - positions[1].center().y).abs() < 3.0);
        let library_tabs = ["Titres", "Artistes", "Albums"];
        assert!(
            library_tabs
                .iter()
                .all(|label| bounds(&output, label).is_none())
        );
        for back in &positions {
            assert!(output.shapes.iter().any(|entry| matches!(
                &entry.shape,
                egui::Shape::LineSegment { points, stroke }
                if points[1].x < points[0].x && (back.left() - points[0].x).abs() < 12.0
                    && (points[0].y - back.center().y).abs() < 3.0
                    && stroke.color == appearance::Palette::RUMBY.on_accent
            )));
            assert!(output.shapes.iter().any(|entry| matches!(
                &entry.shape,
                egui::Shape::Rect(rect)
                if rect.rect.contains(back.center()) && rect.fill == appearance::Palette::RUMBY.accent
            )));
        }

        for (position, action) in [
            (positions[0].center(), LibraryNavigation::Library),
            (positions[1].center(), LibraryNavigation::Artist),
        ] {
            let button = |pressed| egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(
                620.0,
                LibraryPage::ArtistAlbum,
                vec![egui::Event::PointerMoved(position), button(true)],
            );
            assert_eq!(
                render(620.0, LibraryPage::ArtistAlbum, vec![button(false)]).1,
                Some(action)
            );
        }
        let library = render(620.0, LibraryPage::Collection(LibraryView::Tracks), vec![]).0;
        assert!(
            library_tabs
                .iter()
                .all(|label| bounds(&library, label).is_some())
        );
        assert!(bounds(&library, BACK_TO_LIBRARY).is_none());
        assert!(bounds(&library, BACK_TO_ARTIST).is_none());

        let filtered = render(620.0, LibraryPage::Filtered, vec![]).0;
        assert!(
            library_tabs
                .iter()
                .all(|label| bounds(&filtered, label).is_none())
        );
        assert!(bounds(&filtered, BACK_TO_LIBRARY).is_some());

        let artist_page = LibraryPage::Artist {
            tracks: false,
            order: ArtistAlbumOrder::Year,
        };
        let artist = render(620.0, artist_page, vec![]).0;
        assert!(bounds(&artist, "Artistes").is_none());
        let row = [BACK_TO_LIBRARY, "Albums", "Titres", "Tri", "Année"]
            .map(|label| bounds(&artist, label).unwrap());
        assert!(row.windows(2).all(|pair| pair[0].right() < pair[1].left()));
        assert!(
            row.iter()
                .all(|item| (item.center().y - row[0].center().y).abs() < 3.0)
        );
        let narrow = render(260.0, artist_page, vec![]).0;
        assert!(bounds(&narrow, "Année").unwrap().right() < 260.0);
    }

    #[test]
    fn artist_album_order_keeps_name_filter_and_puts_undated_albums_last() {
        let album = |name: &str, production_year, premiere_date: Option<&str>| Item {
            name: name.into(),
            production_year,
            premiere_date: premiere_date.map(str::to_owned),
            ..Default::default()
        };
        let items = [
            album("alpha", None, None),
            album("Live Zebra", Some(2001), None),
            album("live atlas", Some(2001), None),
            album("Live Moon", None, Some("1990-05-06")),
        ];
        assert_eq!(ArtistAlbumOrder::Name.items(&items), [0, 2, 3, 1]);
        let order = ArtistAlbumOrder::Year.items(&items);
        assert_eq!(order, [3, 2, 1, 0]);
        assert_eq!(
            matching_names(&items, " LIVE ", Some(&order))
                .unwrap()
                .collect::<Vec<_>>(),
            [3, 2, 1],
        );
    }

    #[test]
    fn filter_return_is_a_visible_reset_button() {
        let ctx = Context::default();
        theme(&ctx);
        let render = |events| {
            let mut reset = false;
            let output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    reset = ui
                        .horizontal_wrapped(|ui| {
                            filter_return(
                                ui,
                                BACK_TO_PLAYLIST,
                                [
                                    (Filter::Artist, Some("Les essais")),
                                    (Filter::Genre, Some("Jazz")),
                                ],
                            )
                        })
                        .inner;
                },
            );
            (output, reset)
        };
        let (output, _) = render(Vec::new());
        let position = output
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return None;
                };
                (text.galley.text() == BACK_TO_PLAYLIST)
                    .then_some(text.pos + text.galley.rect.center().to_vec2())
            })
            .expect("bouton de retour affiché");
        let button = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        render(vec![egui::Event::PointerMoved(position), button(true)]);
        assert!(render(vec![button(false)]).1);
    }

    #[test]
    fn m3u_import_previews_counts_and_requires_an_explicit_destination() {
        let ctx = Context::default();
        theme(&ctx);
        let sources = crate::desktop::sources::Sources::default();
        let mut transfer = Transfer {
            name: "Trajet".into(),
            ids: vec!["1".into(), "1".into()],
            total: 3,
            unique: 1,
            import: true,
        };
        let mut render = |events, connected| {
            let mut action = None;
            let out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(480.);
                    action = transfer_dialog(
                        ui,
                        &mut transfer,
                        Some("Maison"),
                        &sources,
                        connected,
                        &mut false,
                    );
                },
            );
            (out, action)
        };
        let (output, action) = render(vec![], true);
        assert!(action.is_none());
        let position = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape
                        && text.galley.text() == label
                    {
                        Some(text.pos + text.galley.rect.center().to_vec2())
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        position("2 sur 3 titres");
        position("Titres distincts sur Emby · 1");
        let mut click = |label, connected| {
            // egui uses the previous frame for hit testing after a connection change.
            render(vec![], connected);
            let pos = position(label);
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            render(
                vec![egui::Event::PointerMoved(pos), pointer(true)],
                connected,
            );
            render(vec![pointer(false)], connected).1
        };
        assert!(click("Créer sur Emby", false).is_none());
        assert!(matches!(
            click("Créer en local", false),
            Some(Destination::Local)
        ));
        assert!(matches!(
            click("Créer sur Emby", true),
            Some(Destination::Emby)
        ));
    }

    #[test]
    fn context_menu_adds_to_managed_playlists_and_omits_imported_files() {
        let ctx = Context::default();
        theme(&ctx);
        let playlists = [
            Item {
                id: "managed".into(),
                name: "Playlist gérée".into(),
                path: Some("/emby/data/userplaylists/Managed/Managed.m3u".into()),
                ..Default::default()
            },
            Item {
                id: "imported".into(),
                name: "Fichier importé".into(),
                path: Some("/music/Imported.M3U".into()),
                ..Default::default()
            },
        ];
        let render = |events| {
            let mut origin = egui::Pos2::ZERO;
            let mut choice = None;
            let output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(640.0);
                    let response = navigation_row(ui, "Artiste", false, false);
                    origin = response.rect.center();
                    choice = media_context_menu(
                        &response,
                        PlaylistTargets {
                            items: &playlists,
                            can_create: true,
                        },
                        true,
                    );
                },
            );
            (output, origin, choice)
        };
        let text_pos = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    (text.galley.text() == label)
                        .then_some(text.pos + text.galley.rect.center().to_vec2())
                } else {
                    None
                }
            })
        };
        let pointer = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let (_, origin, _) = render(Vec::new());
        render(vec![
            egui::Event::PointerMoved(origin),
            pointer(origin, egui::PointerButton::Secondary, true),
        ]);
        render(vec![pointer(origin, egui::PointerButton::Secondary, false)]);
        let (out, _, _) = render(Vec::new());
        assert!(text_pos(&out, "Mettre en file d’attente").is_some());
        assert!(text_pos(&out, "Ajouter à une nouvelle playlist…").is_some());
        let submenu = text_pos(&out, "Ajouter à une playlist").unwrap();
        render(vec![
            egui::Event::PointerMoved(submenu),
            pointer(submenu, egui::PointerButton::Primary, true),
        ]);
        render(vec![pointer(submenu, egui::PointerButton::Primary, false)]);
        let (out, _, _) = render(Vec::new());
        assert!(text_pos(&out, "Fichier importé").is_none());
        let target = text_pos(&out, "Playlist gérée").unwrap();
        render(vec![
            egui::Event::PointerMoved(target),
            pointer(target, egui::PointerButton::Primary, true),
        ]);
        let (_, _, choice) = render(vec![pointer(target, egui::PointerButton::Primary, false)]);
        assert!(matches!(choice, Some(MediaChoice::Playlist(id)) if id == "managed"));
    }

    #[test]
    fn artwork_tile_distinguishes_image_double_click_from_caption_click() {
        let ctx = Context::default();
        let cover = ctx.load_texture(
            "Pochette",
            egui::ColorImage::filled([32, 32], appearance::Palette::RUMBY.accent),
            egui::TextureOptions::LINEAR,
        );
        let item = Item {
            name: "Album".into(),
            ..Default::default()
        };
        let frame = |time, events| {
            let mut geometry = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            let mut action = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let (response, art) = item_tile(ui, &item, Some(&cover), 165.0, true, false);
                    geometry = (response.rect, art);
                    action = tile_click(&response, art, true);
                },
            );
            (geometry, action)
        };
        let ((tile, art), _) = frame(0.0, Vec::new());
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let pos = art.center();
        frame(
            0.01,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        assert_eq!(
            frame(0.05, vec![button(pos, false)]).1,
            Some(TileClick::WaitForDoubleClick)
        );
        frame(0.10, vec![button(pos, true)]);
        assert_eq!(
            frame(0.13, vec![button(pos, false)]).1,
            Some(TileClick::Preview)
        );
        let caption = egui::pos2(tile.center().x, art.bottom() + 24.0);
        frame(
            0.65,
            vec![egui::Event::PointerMoved(caption), button(caption, true)],
        );
        assert_eq!(
            frame(0.70, vec![button(caption, false)]).1,
            Some(TileClick::Open)
        );
    }

    #[test]
    fn cover_and_lyrics_split_can_be_dragged_and_keeps_both_panes_visible() {
        let ctx = Context::default();
        theme(&ctx);
        let mut fraction = None;
        let mut frame = |width, height, events| {
            let mut panes = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, height),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| panes = playing_split(ui, &mut fraction, 96.0),
            );
            panes
        };
        let (cover, _) = frame(240.0, 600.0, vec![]);
        assert_eq!(cover.height(), 336.0);
        let (cover, lyrics) = frame(300.0, 600.0, vec![]);
        assert_eq!(cover.height(), 396.0);
        let handle = egui::pos2(cover.center().x, (cover.bottom() + lyrics.top()) / 2.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(300.0, 600.0, vec![egui::Event::PointerMoved(handle)]);
        frame(300.0, 600.0, vec![button(handle, true)]);
        let moved = handle - egui::vec2(0.0, 100.0);
        frame(300.0, 600.0, vec![egui::Event::PointerMoved(moved)]);
        frame(300.0, 600.0, vec![button(moved, false)]);
        let (cover, lyrics) = frame(300.0, 600.0, vec![]);
        assert!((cover.height() - 296.0).abs() <= 1.0);
        assert!((lyrics.height() - 294.0).abs() <= 1.0);
        let (smaller_cover, smaller_lyrics) = frame(300.0, 420.0, vec![]);
        assert!((smaller_cover.height() - cover.height() * 410.0 / 590.0).abs() <= 1.0);
        assert!(smaller_lyrics.height() >= 96.0);
        let small = frame(200.0, 210.0, vec![]);
        assert!(small.0.height() >= 100.0 && small.1.height() >= 96.0);
    }

    #[test]
    fn artist_overview_can_be_resized_with_the_horizontal_separator() {
        let ctx = Context::default();
        theme(&ctx);
        let overview = "Description de l’artiste. ".repeat(350);
        let frame = |events| {
            let mut next = egui::Pos2::ZERO;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 650.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    artist_overview(ui, egui::Id::new("fixture"), &overview);
                    next = ui.next_widget_position();
                },
            );
            next
        };
        frame(Vec::new());
        let before = frame(Vec::new()).y;
        let handle = egui::pos2(350.0, before - 7.0);
        let down = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(handle)]);
        frame(vec![down(handle, true)]);
        let moved = handle + egui::vec2(0.0, 85.0);
        frame(vec![egui::Event::PointerMoved(moved)]);
        frame(vec![down(moved, false)]);
        let after = frame(Vec::new()).y;
        assert!(after > before + 65.0, "{before} → {after}");
    }

    #[test]
    fn sorted_playlist_rows_alternate_backgrounds_in_display_order() {
        let ctx = Context::default();
        theme(&ctx);
        let track = Track::from(&Item {
            name: "Titre".into(),
            ..Default::default()
        });
        let colors = appearance::Palette::RUMBY;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(640.0);
            let table = TrackTable::new(ui, TableLayouts::default().get(ColumnContext::Playlist));
            for (row_index, item_index) in [2, 0, 3, 1].into_iter().enumerate() {
                table.row(
                    ui,
                    row_index,
                    item_index,
                    &track,
                    None,
                    false,
                    false,
                    RowMenu::default(),
                );
            }
        });
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                egui::Shape::Rect(rect) if rect.rect.height() == TRACK_ROW => Some(rect.fill),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills,
            [
                colors.panel,
                colors.background,
                colors.panel,
                colors.background,
            ]
        );
    }

    #[test]
    fn fast_playlist_scrolling_has_no_red_debug_outlines() {
        let ctx = Context::default();
        theme(&ctx);
        let track = Track::from(&Item {
            name: "Titre".into(),
            album_artist: Some("Artiste".into()),
            ..Default::default()
        });
        for offset in [0.0, 270.0, 810.0, 0.0] {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(640.0);
                let table =
                    TrackTable::new(ui, TableLayouts::default().get(ColumnContext::Library));
                ScrollArea::vertical()
                    .max_height(210.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .vertical_scroll_offset(offset)
                    .show_rows(ui, TRACK_ROW, 500, |ui, rows| {
                        for row in rows {
                            table.row(ui, row, row, &track, None, false, false, RowMenu::default());
                        }
                    });
            });
            assert!(
                !output.shapes.iter().any(|shape| matches!(
                    &shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == Color32::RED
                )),
                "diagnostic de défilement visible à l’offset {offset}"
            );
        }
    }

    #[test]
    fn centers_virtual_track_and_allows_scrolling_away() {
        let ctx = Context::default();
        theme(&ctx);
        let target = 330;
        let frame = |time, center, manual_offset| {
            let mut scroll_offset = 0.0;
            let mut expected = 0.0;
            let _ = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let row_step = TRACK_ROW + ui.spacing().item_spacing.y;
                    let mut scroll = ScrollArea::vertical().max_height(210.0);
                    if let Some(offset) = manual_offset {
                        scroll = scroll.vertical_scroll_offset(offset);
                    }
                    let output = scroll.show_rows(ui, TRACK_ROW, 500, |ui, rows| {
                        if center {
                            assert!(!rows.contains(&target));
                            center_track_row(ui, rows.start, target);
                        }
                        for _ in rows {
                            ui.allocate_space(egui::vec2(300.0, TRACK_ROW));
                        }
                    });
                    scroll_offset = output.state.offset.y;
                    expected =
                        target as f32 * row_step + (TRACK_ROW - output.inner_rect.height()) / 2.0;
                },
            );
            (scroll_offset, expected)
        };
        frame(0.0, false, None);
        frame(0.1, true, None);
        frame(0.2, false, None);
        let (offset, expected) = frame(1.0, false, None);
        assert!((offset - expected).abs() <= 2.0, "{offset} != {expected}");

        frame(1.1, false, Some(100.0));
        let (offset, _) = frame(1.2, false, None);
        assert_eq!(offset, 100.0);
    }

    #[test]
    fn follows_the_correct_playlist_entry_when_a_track_appears_twice() {
        let song = Item {
            id: "track".into(),
            name: "Un titre".into(),
            ..Default::default()
        };
        let first_entry = Item {
            playlist_item_id: Some("first".into()),
            ..song.clone()
        };
        let second_entry = Item {
            playlist_item_id: Some("second".into()),
            ..song.clone()
        };
        let playing = Track::from(&second_entry);

        assert_eq!(playing.position_in(&[first_entry, second_entry]), Some(1));
        assert_eq!(playing.position_in(&[song]), Some(0));
    }

    #[test]
    fn full_track_row_single_click_selects_and_double_click_plays() {
        let ctx = Context::default();
        let track = Track::from(&Item {
            name: "Un titre".into(),
            ..Default::default()
        });
        let render = |events, time| {
            let mut blank = egui::Pos2::ZERO;
            let mut action = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(640.0);
                    let table =
                        TrackTable::new(ui, TableLayouts::default().get(ColumnContext::Library));
                    blank = ui.next_widget_position() + egui::vec2(3.0, TRACK_ROW / 2.0);
                    action = table.row(ui, 4, 4, &track, None, false, false, RowMenu::default());
                },
            );
            (blank, action)
        };
        let (point, _) = render(Vec::new(), 0.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = render(vec![egui::Event::PointerMoved(point), click(true)], 0.03);
        assert!(matches!(
            render(vec![click(false)], 0.05).1,
            Some(RowOperation::Select)
        ));
        let _ = render(vec![click(true)], 0.10);
        assert!(matches!(
            render(vec![click(false)], 0.12).1,
            Some(RowOperation::Play)
        ));
    }

    #[test]
    fn track_sort_preserves_source_positions_and_reverses_on_repeat_click() {
        let entries = ["Zéphyr", "Aube", "Horizon"].map(|name| Item {
            name: name.into(),
            ..Default::default()
        });
        let mut order = TrackOrder::default();
        assert_eq!(order.items(&entries, |_| true), [0, 1, 2]);
        order.click(TrackColumn::Title);
        assert_eq!(order.items(&entries, |_| true), [1, 2, 0]);
        order.click(TrackColumn::Title);
        assert_eq!(order.items(&entries, |_| true), [0, 2, 1]);
        order.click(TrackColumn::Position);
        assert_eq!(order.items(&entries, |_| true), [0, 1, 2]);
    }

    #[test]
    fn catalogue_row_opens_artist_and_album_links() {
        let ctx = Context::default();
        let track = Track::from(&Item {
            name: "Titre de test".into(),
            album_artist: Some("Artiste de test".into()),
            album: Some("Album de test".into()),
            album_id: Some("album".into()),
            ..Default::default()
        });
        let render = |events, modifiers| {
            let mut links = [egui::Pos2::ZERO; 2];
            let mut action = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    modifiers,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(640.0);
                    let table =
                        TrackTable::new(ui, TableLayouts::default().get(ColumnContext::Library));
                    let start = ui.next_widget_position();
                    let spacing = ui.spacing().item_spacing.x;
                    let artist = start.x + table.columns[0].width + HANDLE_WIDTH + 2.0 * spacing;
                    links[0] = egui::pos2(artist + 12.0, start.y + 15.0);
                    links[1] = egui::pos2(
                        artist + table.columns[1].width + HANDLE_WIDTH + 2.0 * spacing + 12.0,
                        start.y + 15.0,
                    );
                    action = table.row(ui, 0, 0, &track, None, false, false, RowMenu::default());
                },
            );
            (links, action)
        };
        let (links, _) = render(Vec::new(), egui::Modifiers::NONE);
        for (expected, point) in links.into_iter().enumerate() {
            let press = |pressed, modifiers| egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            let click = |modifiers| {
                let _ = render(
                    vec![egui::Event::PointerMoved(point), press(true, modifiers)],
                    modifiers,
                );
                render(vec![press(false, modifiers)], modifiers).1
            };
            let action = click(egui::Modifiers::NONE);
            assert!(matches!(
                (expected, action),
                (0, Some(RowOperation::Artist)) | (1, Some(RowOperation::Album))
            ));
            for modifiers in [egui::Modifiers::CTRL, egui::Modifiers::SHIFT] {
                assert!(matches!(click(modifiers), Some(RowOperation::Select)));
            }
        }
    }

    #[test]
    fn column_context_menu_changes_only_the_open_context() {
        let ctx = Context::default();
        theme(&ctx);
        let mut layouts = TableLayouts::default();
        let render = |events| {
            let mut edited = None;
            let mut point = egui::Pos2::ZERO;
            let output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(760.0);
                    let layout = layouts.get(ColumnContext::Album);
                    point = ui.next_widget_position() + Vec2::new(16.0, 10.0);
                    edited = TrackTable::new(ui, layout).header(ui, layout, true);
                },
            );
            (output, point, edited)
        };
        let (_, point, _) = render(Vec::new());
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        render(vec![
            egui::Event::PointerMoved(point),
            button(point, egui::PointerButton::Secondary, true),
        ]);
        render(vec![button(point, egui::PointerButton::Secondary, false)]);
        let (output, _, _) = render(Vec::new());
        let field = output
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return None;
                };
                (text.galley.text() == "Année")
                    .then_some(text.pos + text.galley.rect.center().to_vec2())
            })
            .expect("menu des colonnes");
        render(vec![
            egui::Event::PointerMoved(field),
            button(field, egui::PointerButton::Primary, true),
        ]);
        let (_, _, update) = render(vec![button(field, egui::PointerButton::Primary, false)]);
        *layouts.get_mut(ColumnContext::Album) = update.expect("colonne activée");
        assert!(layouts.get(ColumnContext::Album).visible(TrackColumn::Year));
        assert!(
            !layouts
                .get(ColumnContext::Artist)
                .visible(TrackColumn::Year)
        );
        assert!(
            !layouts
                .get(ColumnContext::Library)
                .visible(TrackColumn::Year)
        );
    }

    #[test]
    fn catalogue_header_divider_changes_adjacent_widths() {
        let ctx = Context::default();
        let layouts = TableLayouts::default();
        let layout = layouts.get(ColumnContext::Library);
        let render = |events| {
            let mut handle = egui::Pos2::ZERO;
            let mut resize = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(640.0);
                    let table = TrackTable::new(ui, layout);
                    let start = ui.next_widget_position();
                    handle = egui::pos2(
                        start.x
                            + table.columns[0].width
                            + ui.spacing().item_spacing.x
                            + HANDLE_WIDTH / 2.0,
                        start.y + 10.0,
                    );
                    resize = table.header(ui, layout, true);
                },
            );
            (handle, resize)
        };
        let (handle, _) = render(Vec::new());
        let _ = render(vec![
            egui::Event::PointerMoved(handle),
            egui::Event::PointerButton {
                pos: handle,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let (_, resized) = render(vec![egui::Event::PointerMoved(
            handle + Vec2::new(32.0, 0.0),
        )]);
        let resized = resized.expect("column drag");
        let before: Vec<_> = layout.columns().collect();
        let after: Vec<_> = resized.columns().collect();
        assert!(after[0].1 > before[0].1 && after[1].1 < before[1].1);
        assert!((before[0].1 + before[1].1 - after[0].1 - after[1].1).abs() < 0.01);
        assert_eq!(&before[2..], &after[2..]);
        let json = serde_json::to_string(&resized).unwrap();
        let restored: Columns = serde_json::from_str(&json).unwrap();
        let measure = |width| {
            let mut shares = Vec::new();
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                let table = TrackTable::new(ui, &restored);
                shares = table
                    .columns
                    .iter()
                    .map(|column| column.width / table.space)
                    .collect();
            });
            shares
        };
        for (a, b) in measure(520.0).into_iter().zip(measure(1200.0)) {
            assert!((a - b).abs() < 0.0001);
        }
    }

    #[test]
    fn emby_connection_fields_accept_sequential_typing_and_paste_without_ime() {
        for (password, expected) in [
            (false, "http://emby.local:8096/emby"),
            (true, "example-api-token"),
        ] {
            let ctx = Context::default();
            let id = egui::Id::new("emby_connection_field");
            let mut value = String::new();
            let mut frame = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        connection_field(
                            ui,
                            TextEdit::singleline(&mut value).id(id).password(password),
                        );
                    },
                )
            };

            let _ = frame(Vec::new());
            ctx.memory_mut(|memory| memory.request_focus(id));
            for character in expected.chars() {
                let output = frame(vec![egui::Event::Text(character.to_string())]);
                assert!(ctx.memory(|memory| memory.has_focus(id)));
                assert!(output.platform_output.ime.is_none());
            }
            let _ = frame(vec![egui::Event::Paste("-test".to_owned())]);
            assert_eq!(value, format!("{expected}-test"));
        }
    }
}
