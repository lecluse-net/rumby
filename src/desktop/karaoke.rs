use crate::desktop::i18n::tr;
mod ambience;
mod quality;
mod visuals;
pub(super) use ambience::Settings;
use quality::{Adaptive, Quality};

use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, Context, Frame, Id, Label, Layout, Margin, Modal, RichText, ScrollArea,
    Ui, Vec2, style::ScrollAnimation,
};
use eframe::emath::GuiRounding;

use super::Desktop;
use super::appearance::palette;
use super::controls::{Icon, IconButtonStyle, icon_button};
use super::library::{Lyric, MusicTags};
use super::meters::{self, Lights};
use ambience::{Mode, Theme};
use visuals::{Show, paint_stage};

#[derive(Default)]
pub(super) struct Karaoke {
    pub open: bool,
    pub(super) detached: bool,
    pub(super) music: MusicTags,
    selection: ambience::Selection,
    temporary_theme: Option<Theme>,
    adaptive: Adaptive,
    show: Show,
    centered: Option<(u64, usize, Vec2, bool)>,
    entered_fullscreen: bool,
    cursor_deadline: Option<f64>,
    untimed_reference: Option<(u64, f32)>,
}

impl Karaoke {
    pub fn open(&mut self) {
        self.open = true;
        self.adaptive = Adaptive::default();
        self.cursor_deadline = None;
        self.centered = None;
    }

    pub(super) fn toggle(&mut self, ctx: &Context, has_track: bool) {
        if self.open {
            self.handle(ctx, Action::Close, false);
        } else if has_track {
            self.open();
        }
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &Context) {
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        self.handle(ctx, Action::Fullscreen, fullscreen);
    }

    fn effective_settings(&self, mut configured: Settings) -> Settings {
        if let Some(theme) = self.temporary_theme {
            configured.mode = Mode::Fixed(theme);
        }
        configured
    }

    fn cursor(&mut self, ctx: &Context) {
        let (now, moved) = ctx.input(|input| {
            (
                input.time,
                input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::PointerMoved(_))),
            )
        });
        let deadline = self.cursor_deadline.get_or_insert(now + 1.0);
        if moved || egui::Popup::is_any_open(ctx) {
            *deadline = now + 1.0;
        }
        let remaining = *deadline - now;
        if remaining <= 0.0 {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            // The timer must also fire while playback is paused.
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
        }
    }

    fn handle(&mut self, ctx: &Context, action: Action, fullscreen: bool) {
        match action {
            Action::None => {}
            Action::Ambience(theme) => {
                self.temporary_theme = theme;
                ctx.request_repaint();
            }
            Action::Fullscreen => {
                let enable = !fullscreen;
                self.entered_fullscreen =
                    self.open && enable && ctx.viewport_id() == egui::ViewportId::ROOT;
                ctx.send_viewport_cmd_to(
                    ctx.viewport_id(),
                    egui::ViewportCommand::Fullscreen(enable),
                );
            }
            Action::ToggleWindow | Action::Close => {
                if action == Action::ToggleWindow {
                    self.detached = !self.detached;
                } else {
                    self.open = false;
                    self.detached = false;
                    self.temporary_theme = None;
                }
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                self.centered = None;
                self.untimed_reference = None;
                self.cursor_deadline = None;
                // K can close a detached stage from the main window.
                for viewport in [egui::ViewportId::ROOT, super::windows::stage_id()] {
                    visuals::release(ctx, viewport);
                    ctx.data_mut(|d| {
                        d.remove::<std::sync::Arc<LyricLayout>>(Id::new(("lyric-layout", viewport)))
                    });
                }
                egui::Popup::close_id(ctx, ambience_menu_id());
                if std::mem::take(&mut self.entered_fullscreen) {
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Fullscreen(false),
                    );
                }
            }
        }
        if self.open {
            self.cursor(ctx);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Action {
    #[default]
    None,
    Ambience(Option<Theme>),
    ToggleWindow,
    Fullscreen,
    Close,
}

#[derive(Clone, Copy, Default)]
struct Stage {
    levels: [f32; 2],
    lights: Lights,
    entry: f32,
    instrumental: f32,
    show: Show,
}

pub(super) fn active_line(lyrics: &[Lyric], position: f64) -> Option<usize> {
    lyrics
        .partition_point(|line| line.time.is_some_and(|stamp| stamp <= position))
        .checked_sub(1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cue {
    Timed {
        active: Option<usize>,
        center: usize,
    },
    Untimed(Option<f32>),
}

fn cue(lyrics: &[Lyric], position: f64, duration: f64) -> Cue {
    let Some(first) = lyrics.first() else {
        return Cue::Untimed(None);
    };
    if first.time.is_some() {
        let active = active_line(lyrics, position);
        return Cue::Timed {
            active,
            center: active.unwrap_or(0),
        };
    }
    let line = (position.is_finite() && duration.is_finite() && duration > 0.0).then(|| {
        let progress = (position / duration).clamp(0.0, 1.0);
        (progress * (lyrics.len() - 1) as f64) as f32
    });
    Cue::Untimed(line)
}

#[derive(Clone, Copy)]
enum Scroll {
    Center(Option<usize>, ScrollAnimation),
    Relative { line: f32, reference: Option<f32> },
}

impl Desktop {
    pub(super) fn show_karaoke(&mut self, ctx: &Context) {
        if !self.karaoke.open {
            return;
        }
        let position = self
            .pending_seek
            .unwrap_or_else(|| self.playback.position())
            .max(0.0);
        // The player strip normally consumes the audio feed. A fullscreen
        // stage skips that strip and a detached stage has its own frame clock.
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        if fullscreen || self.karaoke.detached {
            self.playback.meters.refresh(ctx);
        }
        let levels = self.playback.meters.levels();
        let configured = self.interface.karaoke;
        let mut settings = self.karaoke.effective_settings(configured);
        let adaptive = configured.quality == Quality::Auto && self.playback.playing();
        if !adaptive {
            self.karaoke.adaptive = Adaptive::default();
        }
        settings.quality = self.karaoke.adaptive.current(configured.quality);
        let lights = settings.lights(self.playback.meters.lights);
        let selection = self.karaoke.selection.select(
            &self.karaoke.music.genre,
            self.current
                .as_ref()
                .map_or("", |track| track.artist.as_str()),
            self.detail_version,
            settings.mode,
        );
        // Use the same tempo as the player, including formats without a native tag reader.
        let player_bpm = self
            .playback
            .technical
            .as_ref()
            .map(|format| format.bpm as f32);
        self.karaoke.show.style =
            visuals::Style::selected(&self.karaoke.music, player_bpm, lights, selection, settings);
        self.karaoke.show.advance(
            self.detail_version,
            self.playback.position(),
            levels,
            lights,
        );
        self.karaoke
            .show
            .envelope(position, self.playback.duration, levels);
        let lyrics = self.analysis.lyrics().unwrap_or_default();
        let has_lyrics = lyrics.iter().any(|line| !line.text.trim().is_empty());
        let stage = Stage {
            instrumental: ctx.animate_bool_with_time(
                Id::new("karaoke-instrumental"),
                !has_lyrics,
                0.6,
            ),
            levels,
            lights,
            show: self.karaoke.show,
            entry: entry_signal(lyrics, position),
        };
        let cue = cue(lyrics, position, self.playback.duration);
        if self.playback.playing() {
            let interval = if settings.quality == Quality::Economy {
                33
            } else {
                16
            };
            ctx.request_repaint_after(Duration::from_millis(interval));
        }
        let version = self.detail_version;
        let window_size = ctx.content_rect().size();
        let (active, scroll, target) = match cue {
            Cue::Timed { active, center } => {
                let target = (version, center, window_size, fullscreen);
                let (center, animation) = match self.karaoke.centered {
                    Some(previous) if previous == target => (None, ScrollAnimation::none()),
                    Some((previous_version, _, previous_size, was_fullscreen))
                        if previous_version == version
                            && previous_size == window_size
                            && was_fullscreen == fullscreen =>
                    {
                        (Some(center), ScrollAnimation::default())
                    }
                    _ => (Some(center), ScrollAnimation::none()),
                };
                (active, Scroll::Center(center, animation), Some(target))
            }
            Cue::Untimed(Some(line)) => {
                let reference = self
                    .karaoke
                    .untimed_reference
                    .filter(|&(previous_version, _)| previous_version == version)
                    .map(|(_, reference)| reference);
                (None, Scroll::Relative { line, reference }, None)
            }
            Cue::Untimed(None) => (None, Scroll::Center(None, ScrollAnimation::none()), None),
        };
        let title = self.current.as_ref().map_or_else(
            || tr("Karaoké").to_string(),
            |track| {
                if track.artist.is_empty() {
                    track.title.clone()
                } else {
                    format!("{} · {}", track.title, track.artist)
                }
            },
        );
        let mut measured = false;
        let mut untimed_reference = None;
        let started = std::time::Instant::now();
        let modal = overlay(ctx, fullscreen, stage, |ui| {
            let action = header(
                ui,
                &title,
                fullscreen,
                configured.mode,
                self.karaoke.temporary_theme,
                |ui| self.transport_buttons(ui, ctx, false),
            );
            meters::with_timeline(ui, stage.levels, |ui| self.transport_timeline(ui));
            ui.add_space(8.0);
            measured = !ui.is_sizing_pass();
            if has_lyrics && let Some(lyrics) = self.analysis.lyrics() {
                untimed_reference = ui
                    .push_id(("karaoke-track", version), |ui| {
                        lyrics_view(ui, lyrics, active, scroll).inner
                    })
                    .inner;
            }
            action
        });
        if adaptive && measured {
            self.karaoke
                .adaptive
                .observe(ctx.input(|i| i.time), started.elapsed().as_secs_f64());
        }
        if measured {
            self.karaoke.centered = target;
            if let Some(reference) = untimed_reference {
                self.karaoke.untimed_reference = Some((version, reference));
            }
        }
        let action = if modal.should_close() {
            Action::Close
        } else {
            modal.inner
        };
        if matches!(action, Action::Close) {
            self.pending_seek = None;
        }
        self.karaoke.handle(ctx, action, fullscreen);
    }
}

// Fit the whole stage, including the lights at the edges, without resizing the player.
fn stage_size(available: Vec2) -> Vec2 {
    let unit = (available.x / 16.).min(available.y / 9.);
    egui::vec2(16., 9.) * unit
}

fn overlay(
    ctx: &Context,
    fullscreen: bool,
    stage: Stage,
    body: impl FnOnce(&mut Ui) -> Action,
) -> egui::ModalResponse<Action> {
    let margin = 22;
    let screen = ctx.content_rect();
    let padding = Vec2::splat(f32::from(margin) * 2.0);
    let style = ctx.style_of(egui::Theme::Dark);
    let id = Id::new("rumby-karaoke");
    let fill_window = fullscreen || ctx.viewport_id() == super::windows::stage_id();
    let (frame, backdrop, scale) = if fill_window {
        // The modal may be invisible on its first sizing pass. Cover the
        // viewport independently, including letterboxing and resize frames.
        ctx.layer_painter(egui::LayerId::background())
            .rect_filled(screen, 0.0, Color32::BLACK);
        (Frame::NONE, Color32::BLACK, 1.0)
    } else {
        (Frame::popup(&style), Color32::from_black_alpha(112), 0.88)
    };
    let stage_size = stage_size(screen.size()) * scale;
    let size = stage_size - padding;
    // Position from the current viewport, not egui's previous frame measurement.
    let offset = (screen.size() - stage_size) * 0.5 - Vec2::splat(frame.stroke.width);
    let area = Modal::default_area(id)
        .anchor(egui::Align2::LEFT_TOP, offset)
        .constrain(false)
        .fade_in(!fill_window);
    let modal = Modal::new(id).backdrop_color(backdrop).area(area);
    let frame = frame
        .inner_margin(Margin::same(margin))
        .fill(style.visuals.window_fill().gamma_multiply(0.84));
    modal.frame(frame).show(ctx, |ui| {
        ui.set_style(style);
        let size = size.max(Vec2::splat(1.0));
        ui.set_width(size.x);
        ui.set_height(size.y);
        let colors = palette(ui);
        let bounds = egui::Rect::from_center_size(screen.center(), stage_size);
        paint_stage(ui, bounds, colors, stage);
        body(ui)
    })
}

fn ambience_menu_id() -> Id {
    Id::new("karaoke-ambience-menu")
}

fn ambience_button(ui: &mut Ui, configured: Mode, current: Option<Theme>) -> Action {
    let saved = match configured {
        Mode::Auto => tr("Selon le genre"),
        Mode::Random => tr("Aléatoire par morceau"),
        Mode::Procedural => tr("Sans image de fond"),
        Mode::Fixed(theme) => theme.label(),
    };
    let default = format!("{} · {saved}", tr("Selon la configuration"));
    let label = format!(
        "{} · {}",
        tr("Ambiance du karaoké"),
        current.map(Theme::label).unwrap_or(&default)
    );
    let button = icon_button(
        ui,
        Icon::Ambience,
        &label,
        true,
        current.is_some(),
        IconButtonStyle::Plain,
    );
    if let Some(theme) = current {
        ui.painter().circle_filled(
            button.rect.right_bottom() - Vec2::splat(6.),
            3.5,
            theme.colors()[0],
        );
    }

    let mut action = Action::None;
    egui::Popup::menu(&button)
        .id(ambience_menu_id())
        .align(egui::RectAlign::BOTTOM_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(438.)
        .show(|ui| {
            ui.spacing_mut().interact_size.y = 25.;
            ui.spacing_mut().item_spacing.y = 3.;
            if ui.radio(current.is_none(), default).clicked() {
                action = Action::Ambience(None);
                ui.close();
            }
            ui.separator();
            ui.strong(tr("Pour cette session de karaoké"));
            ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 200.).max(112.))
                .show(ui, |ui| {
                    ui.columns(2, |columns| {
                        let rows = Theme::ALL.len().div_ceil(2);
                        for (i, &theme) in Theme::ALL.iter().enumerate() {
                            let column = &mut columns[i / rows];
                            if column
                                .radio(current == Some(theme), theme.label())
                                .clicked()
                            {
                                action = Action::Ambience(Some(theme));
                                column.close();
                            }
                        }
                    });
                });
        });
    action
}

fn header(
    ui: &mut Ui,
    title: &str,
    fullscreen: bool,
    configured: Mode,
    current: Option<Theme>,
    buttons: impl FnOnce(&mut Ui),
) -> Action {
    let action = ui
        .horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 38.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = icon_button(
                    ui,
                    Icon::Close,
                    tr("Fermer le karaoké (K ou Échap)"),
                    true,
                    false,
                    IconButtonStyle::Plain,
                )
                .clicked();
                let toggle = icon_button(
                    ui,
                    Icon::Fullscreen(fullscreen),
                    if fullscreen {
                        tr("Quitter le plein écran (F)")
                    } else {
                        tr("Plein écran (F)")
                    },
                    true,
                    fullscreen,
                    IconButtonStyle::Plain,
                )
                .clicked();
                let detached = ui.ctx().viewport_id() == super::windows::stage_id();
                let switch_window = icon_button(
                    ui,
                    Icon::Detach(detached),
                    if detached {
                        tr("Rattacher le karaoké au lecteur")
                    } else {
                        tr("Détacher la fenêtre de karaoké")
                    },
                    true,
                    detached,
                    IconButtonStyle::Plain,
                )
                .clicked();
                let ambience = ambience_button(ui, configured, current);
                // Six square buttons, separator, loading indicator and seven gaps.
                let width = 6.0 * ui.spacing().interact_size.y
                    + 6.0
                    + 14.0
                    + 7.0 * ui.spacing().item_spacing.x;
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 38.0),
                    Layout::left_to_right(Align::Center),
                    buttons,
                );
                ui.add_space(8.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(title).strong()).truncate());
                });
                if close {
                    Action::Close
                } else if toggle {
                    Action::Fullscreen
                } else if switch_window {
                    Action::ToggleWindow
                } else {
                    ambience
                }
            })
            .inner
        })
        .inner;
    ui.add_space(8.0);
    action
}

// A long gap is only a hint of an instrumental break. Never guess from untimed text.
fn entry_signal(lyrics: &[Lyric], position: f64) -> f32 {
    let next = lyrics.partition_point(|line| line.time.is_some_and(|t| t < position - 0.3));
    let Some(line) = lyrics.get(next) else {
        return 0.0;
    };
    let Some(time) = line.time else { return 0.0 };
    if line.text.trim().is_empty()
        || (next > 0
            && !lyrics[next - 1].text.trim().is_empty()
            && lyrics[next - 1].time.is_none_or(|last| time - last < 7.0))
    {
        return 0.0;
    }
    let remaining = (time - position) as f32;
    (1.0 - remaining.max(0.0) / 3.0 + remaining.min(0.0) / 0.3).clamp(0.0, 1.0)
}

// Keep offsets, not galleys or strings. Wrapped lines can have different heights.
struct LyricLayout {
    track: Id,
    width: f32,
    font_size: f32,
    pixels_per_point: f32,
    rows: Vec<egui::Rangef>,
}

impl LyricLayout {
    fn visible(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let start = self.rows.partition_point(|row| row.max < top);
        let end = self.rows.partition_point(|row| row.min <= bottom);
        start.saturating_sub(1)..(end + 1).min(self.rows.len())
    }
}

fn lyrics_view(
    ui: &mut Ui,
    lyrics: &[Lyric],
    active_line: Option<usize>,
    scroll: Scroll,
) -> egui::scroll_area::ScrollAreaOutput<Option<f32>> {
    ui.spacing_mut().scroll.fade.strength = 0.0;
    const REFERENCE_WIDTH: f32 = 1920.0;
    const REFERENCE_FONT_SIZE: f32 = 41.0;
    let window_width = stage_size(ui.ctx().content_rect().size()).x;
    let font_size = (REFERENCE_FONT_SIZE * window_width / REFERENCE_WIDTH).max(1.0);
    let padding = ((ui.available_height() - font_size * 1.4) * 0.5).max(0.0);
    let colors = palette(ui);
    let animated = matches!(scroll, Scroll::Center(_, animation) if animation.duration.max > 0.0);
    ScrollArea::vertical()
        .id_salt("karaoke-lyrics")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .animated(animated)
        .show_viewport(ui, |ui, viewport| {
            let origin = ui.max_rect().top();
            let padding = padding.round_ui();
            // The caller scopes this UI to detail_version. Retain one layout per viewport.
            let key = Id::new(("lyric-layout", ui.ctx().viewport_id()));
            let track = ui.id();
            let width = ui.available_width();
            let pixels_per_point = ui.ctx().pixels_per_point();
            let cached = ui
                .data(|d| d.get_temp::<std::sync::Arc<LyricLayout>>(key))
                .filter(|layout| {
                    layout.track == track
                        && layout.width == width
                        && layout.font_size == font_size
                        && layout.pixels_per_point == pixels_per_point
                        && layout.rows.len() == lyrics.len()
                });
            let layout = ui
                .vertical_centered(|ui| {
                    let spacing = (font_size * 0.48).round_ui();
                    ui.spacing_mut().item_spacing.y = spacing;
                    let visible = cached.as_ref().map_or(0..lyrics.len(), |layout| {
                        layout.visible(viewport.top() - padding, viewport.bottom() - padding)
                    });
                    let skip = cached
                        .as_ref()
                        .and_then(|l| l.rows.get(visible.start))
                        .map_or(0., |r| r.min);
                    ui.add_space(padding + skip);
                    let mut rows = Vec::new();
                    for index in visible {
                        let lyric = &lyrics[index];
                        let active = active_line == Some(index);
                        let value = if lyric.text.is_empty() {
                            " "
                        } else {
                            lyric.text.as_str()
                        };
                        let text = RichText::new(value).size(font_size).color(if active {
                            colors.highlight
                        } else {
                            colors.text
                        });
                        let label = ui.add(
                            Label::new(if active { text.strong() } else { text })
                                .halign(Align::Center)
                                .wrap()
                                .selectable(false),
                        );
                        if cached.is_none() {
                            rows.push(egui::Rangef::new(
                                label.rect.top() - origin - padding,
                                label.rect.bottom() - origin - padding,
                            ));
                        }
                    }
                    let layout = cached.unwrap_or_else(|| {
                        let layout = std::sync::Arc::new(LyricLayout {
                            track,
                            width,
                            font_size,
                            pixels_per_point,
                            rows,
                        });
                        ui.data_mut(|d| d.insert_temp(key, layout.clone()));
                        layout
                    });
                    if let Some(last) = layout.rows.last() {
                        ui.set_min_height(padding * 2. + last.max + spacing);
                    }
                    layout
                })
                .inner;
            if let Scroll::Center(Some(center), animation) = scroll
                && let Some(row) = layout.rows.get(center)
            {
                let mut rect = ui.max_rect();
                rect.min.y = origin + padding + row.min;
                rect.max.y = origin + padding + row.max;
                ui.scroll_to_rect_animation(rect, Some(Align::Center), animation);
                ui.ctx().request_repaint();
            }
            let Scroll::Relative { line, reference } = scroll else {
                return None;
            };
            let index = line as usize;
            let first = layout.rows.get(index)?.center();
            let next = layout.rows.get(index + 1).map_or(first, |row| row.center());
            let center = egui::lerp(first..=next, line.fract());
            let estimate = (padding + center - viewport.height() * 0.5).max(0.0);
            if !ui.is_sizing_pass() {
                // Move the current scroll offset by the change in the estimate.
                // The scroll area's own wheel and drag handling supply any manual offset.
                let delta = estimate - reference.unwrap_or(viewport.top());
                if delta != 0.0 {
                    ui.scroll_with_delta_animation(
                        egui::vec2(0.0, -delta),
                        ScrollAnimation::none(),
                    );
                    ui.ctx().request_repaint();
                }
            }
            Some(estimate)
        })
}

#[cfg(test)]
mod tests {
    use super::super::appearance::Palette;
    use super::*;
    use egui::{Pos2, Rect, Shape};

    fn test_overlay(
        ctx: &Context,
        title: &str,
        fullscreen: bool,
        stage: Stage,
        body: impl FnOnce(&mut Ui),
    ) -> egui::ModalResponse<Action> {
        overlay(ctx, fullscreen, stage, |ui| {
            let action = header(ui, title, fullscreen, Mode::Auto, None, |ui| {
                for i in 0..6 {
                    if i == 4 {
                        ui.add(egui::Separator::default().spacing(6.0));
                    }
                    ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
                }
                ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
            });
            body(ui);
            action
        })
    }

    #[test]
    fn temporary_theme_preserves_settings_and_resets_on_close() {
        let ctx = Context::default();
        for mode in [
            Mode::Auto,
            Mode::Random,
            Mode::Procedural,
            Mode::Fixed(Theme::Folk),
        ] {
            let saved = Settings {
                mode,
                quality: Quality::Balanced,
                intensity: 72,
                bass: 135,
                gentle: true,
            };
            let mut karaoke = Karaoke::default();
            karaoke.open();
            let original = karaoke.selection.select("jazz", "", 1, mode);
            karaoke.handle(&ctx, Action::Ambience(Some(Theme::Rock)), false);
            let active = karaoke.effective_settings(saved);
            assert_eq!(
                active,
                Settings {
                    mode: Mode::Fixed(Theme::Rock),
                    ..saved
                }
            );
            assert_eq!(
                karaoke.selection.select("jazz", "", 1, active.mode).main,
                Some(Theme::Rock)
            );
            karaoke.handle(&ctx, Action::Ambience(None), false);
            assert_eq!(karaoke.effective_settings(saved), saved);
            assert_eq!(karaoke.selection.select("jazz", "", 1, mode), original);
            karaoke.handle(&ctx, Action::Ambience(Some(Theme::Pop)), false);
            karaoke.handle(&ctx, Action::Fullscreen, false);
            assert_eq!(
                karaoke.effective_settings(saved).mode,
                Mode::Fixed(Theme::Pop)
            );
            karaoke.toggle(&ctx, true);
            karaoke.open();
            assert_eq!(karaoke.effective_settings(saved), saved);
        }
    }

    #[test]
    fn ambience_menu_lists_every_theme_and_returns_to_configuration() {
        for fullscreen in [false, true] {
            let ctx = Context::default();
            let mut karaoke = Karaoke::default();
            karaoke.open();
            let frame = |karaoke: &mut Karaoke, events| {
                ctx.run_ui(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 560.))),
                        ..Default::default()
                    },
                    |_| {
                        let modal = overlay(&ctx, fullscreen, Stage::default(), |ui| {
                            header(
                                ui,
                                "Rumby",
                                fullscreen,
                                Mode::Procedural,
                                karaoke.temporary_theme,
                                |_| {},
                            )
                        });
                        assert!(!modal.should_close());
                        karaoke.handle(&ctx, modal.inner, fullscreen);
                    },
                )
            };
            let click = |karaoke: &mut Karaoke, pos| {
                frame(karaoke, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        karaoke,
                        vec![egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                }
                frame(karaoke, vec![]);
                frame(karaoke, vec![])
            };
            let text_center = |out: &egui::FullOutput, label: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t)
                            if t.galley.text() == label
                                && s.clip_rect.contains(t.visual_bounding_rect().center()) =>
                        {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing {label}"))
            };
            frame(&mut karaoke, vec![]);
            let out = frame(&mut karaoke, vec![]);
            let icon = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Circle(c) if c.radius == 10.5 => Some(c.center),
                    _ => None,
                })
                .unwrap();
            let menu = click(&mut karaoke, icon);
            for theme in Theme::ALL {
                text_center(&menu, theme.label());
            }
            let choice = text_center(&menu, Theme::Cinema.label());
            click(&mut karaoke, choice);
            assert_eq!(karaoke.temporary_theme, Some(Theme::Cinema));
            assert!(!egui::Popup::is_any_open(&ctx));
            let menu = click(&mut karaoke, icon);
            let saved = format!(
                "{} · {}",
                tr("Selon la configuration"),
                tr("Sans image de fond")
            );
            click(&mut karaoke, text_center(&menu, &saved));
            assert_eq!(karaoke.temporary_theme, None);
            assert!(karaoke.open);
        }
    }

    #[test]
    fn cursor_hides_after_one_second_and_returns_on_motion() {
        let ctx = Context::default();
        for fullscreen in [false, true] {
            let mut karaoke = Karaoke::default();
            karaoke.open();
            let mut draw = |time, events, action| {
                ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |_| {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        karaoke.handle(&ctx, action, fullscreen);
                    },
                )
                .platform_output
                .cursor_icon
            };
            let t = if fullscreen { 10.0 } else { 0.0 };
            use egui::CursorIcon::{None as Hidden, PointingHand};
            assert_eq!(draw(t, vec![], Action::None), PointingHand);
            assert_eq!(draw(t + 0.99, vec![], Action::None), PointingHand);
            assert_eq!(draw(t + 1.0, vec![], Action::None), Hidden);
            assert_eq!(
                draw(
                    t + 2.0,
                    vec![egui::Event::PointerMoved(egui::pos2(14.0, 25.0))],
                    Action::None
                ),
                PointingHand
            );
            assert_eq!(draw(t + 3.0, vec![], Action::None), Hidden);
            assert_eq!(draw(t + 3.1, vec![], Action::Close), PointingHand);
        }
    }

    #[test]
    fn karaoke_is_dark_without_changing_the_player_theme() {
        use super::super::appearance::{self, SystemPalettes, Theme};
        let system = SystemPalettes::default();
        for theme in Theme::ALL {
            let ctx = Context::default();
            let player = theme.palette(&system);
            appearance::apply(&ctx, player);
            for fullscreen in [false, true] {
                let _ = ctx.run_ui(Default::default(), |root| {
                    test_overlay(&ctx, "Titre", fullscreen, Stage::default(), |ui| {
                        let colors = palette(ui);
                        assert!(ui.visuals().dark_mode && colors.dark);
                        assert_eq!(ui.visuals().window_fill(), colors.panel);
                        if player.dark {
                            assert_eq!(colors, player);
                        } else {
                            assert_ne!(colors.accent, Palette::RUMBY.accent);
                        }
                    });
                    assert_eq!(palette(root), player);
                    assert_eq!(root.visuals().dark_mode, player.dark);
                });
            }
        }
    }

    #[test]
    fn fullscreen_has_an_opaque_base_even_on_the_first_uhd_frame() {
        let ctx = Context::default();
        for size in [[3840., 2160.], [1920., 1080.], [3840., 2160.]] {
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            let frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |_| {
                    test_overlay(&ctx, "Titre", true, Stage::default(), |_| {});
                },
            );
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
                Shape::Rect(r) if r.rect == screen && r.fill == Color32::BLACK
                    && s.clip_rect.contains_rect(screen))));
        }
    }

    #[test]
    fn stage_fits_the_viewport_and_restores_the_window_frame() {
        let ctx = Context::default();
        for (fullscreen, width, height) in [
            (false, 900.0, 560.0),
            (true, 1920.0, 1080.0),
            (true, 1365.0, 767.0),
            (true, 1024., 768.),
            (true, 2560., 1080.),
            (false, 2560., 1080.),
            (false, 900., 1200.),
            (false, 900.0, 560.0),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height));
            let draw = || {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        predicted_dt: 0.1,
                        ..Default::default()
                    },
                    |_| {
                        test_overlay(&ctx, "Titre", fullscreen, Stage::default(), |_| {});
                    },
                )
            };
            draw();
            let output = draw();
            let bounds = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.vertices.len() > 100 => Some(s.clip_rect),
                    _ => None,
                })
                .unwrap();
            let scale = if fullscreen { 1. } else { 0.88 };
            assert!(screen.contains_rect(bounds));
            assert!(bounds.center().distance(screen.center()) < 0.01);
            assert!((bounds.aspect_ratio() - 16. / 9.).abs() < 0.0001);
            assert!(
                (bounds.width() - width * scale).abs() < 0.01
                    || (bounds.height() - height * scale).abs() < 0.01
            );
            if fullscreen {
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                    Shape::Rect(r) if r.rect == screen && r.fill == Color32::BLACK)));
            }
        }
    }

    #[test]
    fn waveform_between_meters_seeks_both_ways() {
        let ctx = Context::default();
        for fullscreen in [false, true] {
            let frame = |position: &mut f64, events| {
                let mut slider = Rect::NOTHING;
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(900.0, 560.0),
                        )),
                        events,
                        predicted_dt: 0.1,
                        ..Default::default()
                    },
                    |_| {
                        test_overlay(&ctx, "Titre", fullscreen, Stage::default(), |ui| {
                            meters::with_timeline(ui, [0.0; 2], |ui| {
                                slider = super::super::view::timeline(
                                    ui,
                                    position,
                                    200.0,
                                    true,
                                    &[0.5, 1.0, 0.75],
                                )
                                .rect;
                            });
                        });
                    },
                );
                (output, slider)
            };
            let mut position = 100.0;
            frame(&mut position, vec![]);
            let (output, slider) = frame(&mut position, vec![]);
            let bezels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Rect(r)
                        if r.rect.size() == egui::vec2(108.0, 52.0)
                            && s.clip_rect.contains_rect(r.rect) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(bezels.len(), 2);
            assert!(bezels[0].right() < slider.left() && slider.right() < bezels[1].left());
            for bezel in bezels {
                assert!((bezel.center().y - slider.center().y).abs() <= 1.0);
            }
            assert_eq!(slider.height(), 38.0);
            let wave = output.shapes.iter().filter(|s| {
                matches!(&s.shape,
                    Shape::LineSegment {stroke, ..} if stroke.color == Palette::RUMBY.waveform
                )
            });
            assert_eq!(wave.count(), 3);
            let click = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for fraction in [0.75, 0.25] {
                let pos = egui::pos2(egui::lerp(slider.x_range(), fraction), slider.center().y);
                frame(
                    &mut position,
                    vec![egui::Event::PointerMoved(pos), click(pos, true)],
                );
                frame(&mut position, vec![click(pos, false)]);
                assert!(
                    (position - 200.0 * f64::from(fraction)).abs() < 3.0,
                    "{position}"
                );
            }
            let start = slider.center();
            let end = slider.right_center() - egui::vec2(12.0, 0.0);
            frame(
                &mut position,
                vec![egui::Event::PointerMoved(start), click(start, true)],
            );
            frame(&mut position, vec![egui::Event::PointerMoved(end)]);
            assert!(position > 190.0);
            frame(&mut position, vec![click(end, false)]);
            assert!(position > 190.0);
        }
    }

    #[test]
    fn window_button_left_of_fullscreen_works_in_both_viewports() {
        let ctx = Context::default();
        let mut karaoke = Karaoke::default();
        karaoke.open();
        for id in [egui::ViewportId::ROOT, super::super::windows::stage_id()] {
            let frame = |karaoke: &mut Karaoke, events| {
                let mut input = egui::RawInput {
                    viewport_id: id,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(720., 405.))),
                    events,
                    ..Default::default()
                };
                input.viewports.entry(id).or_default();
                ctx.run_ui(input, |_| {
                    let modal = test_overlay(&ctx, "Rumby", true, Stage::default(), |_| {});
                    karaoke.handle(&ctx, modal.inner, true);
                })
            };
            frame(&mut karaoke, vec![]);
            let shown = frame(&mut karaoke, vec![]);
            let corners = shown
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(p) if p.points.len() == 3 && !p.closed => Some(p.points[1]),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let pos = Rect::from_points(&corners).center()
                - egui::vec2(38. + ctx.global_style().spacing.item_spacing.x, 0.);
            frame(&mut karaoke, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &mut karaoke,
                    vec![egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
            assert!(karaoke.open);
            assert_eq!(karaoke.detached, id == egui::ViewportId::ROOT);
        }
    }

    #[test]
    fn switching_windows_preserves_the_theme_and_restores_player_fullscreen() {
        let ctx = Context::default();
        let mut karaoke = Karaoke::default();
        karaoke.open();
        karaoke.handle(&ctx, Action::Ambience(Some(Theme::Jazz)), false);
        karaoke.handle(&ctx, Action::Fullscreen, false);
        let out = ctx.run_ui(Default::default(), |_| {
            karaoke.handle(&ctx, Action::ToggleWindow, true);
        });
        assert!(karaoke.open && karaoke.detached);
        assert!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(false)))
        );
        karaoke.handle(&ctx, Action::ToggleWindow, false);
        assert!(karaoke.open && !karaoke.detached);
        assert_eq!(karaoke.temporary_theme, Some(Theme::Jazz));
        karaoke.handle(&ctx, Action::ToggleWindow, false);
        karaoke.toggle(&ctx, true);
        karaoke.open();
        assert!(!karaoke.detached);
        assert_eq!(karaoke.temporary_theme, None);
    }

    #[test]
    fn karaoke_fullscreen_button_changes_the_root_viewport_and_restores_it_on_close() {
        let ctx = Context::default();
        let mut karaoke = Karaoke::default();
        karaoke.open();
        let frame = |karaoke: &mut Karaoke, fullscreen, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 560.0))),
                    events,
                    ..Default::default()
                },
                |_| {
                    let modal =
                        test_overlay(&ctx, "Titre testé", fullscreen, Stage::default(), |_| {});
                    let action = if modal.should_close() {
                        Action::Close
                    } else {
                        modal.inner
                    };
                    karaoke.handle(&ctx, action, fullscreen);
                },
            )
        };
        frame(&mut karaoke, false, vec![]);
        let shown = frame(&mut karaoke, false, vec![]);
        let corners = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    Shape::Path(path) if path.points.len() == 3 && !path.closed => {
                        Some(path.points[1])
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let bounds = Rect::from_points(&corners(&shown));
        assert_eq!(bounds.size(), Vec2::splat(16.0));
        let button = bounds.center();
        let click = |pressed| egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut karaoke, false, vec![egui::Event::PointerMoved(button)]);
        frame(&mut karaoke, false, vec![click(true)]);
        let entered = frame(&mut karaoke, false, vec![click(false)]);
        let command = |output: egui::FullOutput, wanted| {
            output.viewport_output[&egui::ViewportId::ROOT].commands.iter()
                .any(|command| matches!(command, egui::ViewportCommand::Fullscreen(value) if *value == wanted))
        };
        assert!(command(entered, true));
        assert!(karaoke.open);
        let shown = frame(&mut karaoke, true, vec![]);
        assert_eq!(Rect::from_points(&corners(&shown)).size(), Vec2::splat(6.0));
        let closed = frame(
            &mut karaoke,
            true,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(command(closed, false));
        assert!(!karaoke.open);
    }

    #[test]
    fn entry_light_guides_starts_and_reprises_only() {
        let lyrics = [4.0, 7.0, 18.0].map(|time| Lyric {
            time: Some(time),
            text: "Chant".into(),
        });
        assert_eq!(entry_signal(&lyrics, 2.5), 0.5);
        assert_eq!(entry_signal(&lyrics, 4.0), 1.0);
        assert_eq!(entry_signal(&lyrics, 6.0), 0.0);
        assert_eq!(entry_signal(&lyrics, 17.0), 1.0 - 1.0 / 3.0);
        assert_eq!(entry_signal(&lyrics, 19.0), 0.0);
        assert_eq!(
            entry_signal(
                &[Lyric {
                    time: None,
                    text: "Libre".into()
                }],
                0.0
            ),
            0.0
        );
    }

    #[test]
    fn timed_and_untimed_lyrics_follow_playback_and_seeks() {
        let mut lyrics: Vec<_> = (0..12)
            .map(|index| Lyric {
                time: Some((index + 1) as f64 * 4.0),
                text: format!("Vers {index}"),
            })
            .collect();
        assert_eq!(
            cue(&lyrics, 0.0, 65.0),
            Cue::Timed {
                active: None,
                center: 0
            }
        );
        assert_eq!(
            cue(&lyrics, 21.0, 65.0),
            Cue::Timed {
                active: Some(4),
                center: 4
            }
        );
        assert_eq!(
            cue(&lyrics, 4.0, 65.0),
            Cue::Timed {
                active: Some(0),
                center: 0
            }
        );
        assert_eq!(
            cue(&lyrics, 60.0, 65.0),
            Cue::Timed {
                active: Some(11),
                center: 11
            }
        );

        for lyric in &mut lyrics {
            lyric.time = None;
        }
        assert_eq!(cue(&lyrics, 32.5, 65.0), Cue::Untimed(Some(5.5)));
        assert_eq!(cue(&lyrics, 65.0, 65.0), Cue::Untimed(Some(11.0)));
        assert_eq!(cue(&lyrics, 1.0, 0.0), Cue::Untimed(None));
        assert_eq!(cue(&[], 5.0, 65.0), Cue::Untimed(None));
    }

    #[test]
    fn karaoke_text_scales_with_window_width() {
        let ctx = Context::default();
        let lyrics = [Lyric {
            time: None,
            text: "Vers de référence".into(),
        }];
        for (width, height, expected) in [
            (1280.0, 720.0, 41.0 * 2.0 / 3.0),
            (1920.0, 1080.0, 41.0),
            (2560.0, 1080.0, 41.0),
            (2560.0, 1440.0, 41.0 * 4.0 / 3.0),
            (3840.0, 2160.0, 82.0),
        ] {
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, height))),
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(width * 0.8);
                    lyrics_view(
                        ui,
                        &lyrics,
                        None,
                        Scroll::Center(None, ScrollAnimation::none()),
                    );
                },
            );
            let size = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::Text(text) if text.galley.text() == lyrics[0].text => {
                        Some(text.galley.job.sections[0].format.font_id.size)
                    }
                    _ => None,
                })
                .expect("paroles visibles");
            assert!(
                (size - expected).abs() < 0.1,
                "{width}: {size} au lieu de {expected}"
            );
        }
    }

    #[test]
    fn long_lyrics_reuse_wrapped_rows_and_seek_outside_the_viewport() {
        let ctx = Context::default();
        let lyrics: Vec<_> = (0..1000)
            .map(|i| Lyric {
                time: Some(i as f64),
                text: if i % 3 == 0 {
                    "Quelques mots à chanter ensemble ".repeat(7)
                } else {
                    format!("Vers {i}")
                },
            })
            .collect();
        let frame = |width, center| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 420.))),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                lyrics_view(
                    ui,
                    &lyrics,
                    Some(901),
                    Scroll::Center(center, ScrollAnimation::none()),
                );
            })
        };
        let key = Id::new(("lyric-layout", ctx.viewport_id()));
        let layout = || ctx.data(|d| d.get_temp::<std::sync::Arc<LyricLayout>>(key).unwrap());
        frame(800., None);
        let before = layout();
        assert!(before.rows[0].span() > before.rows[1].span());
        frame(800., Some(901));
        let out = frame(800., None);
        assert!(std::sync::Arc::ptr_eq(&before, &layout()));
        let target = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Vers 901" => {
                    Some(t.visual_bounding_rect().center().y)
                }
                _ => None,
            })
            .unwrap();
        assert!((target - 210.).abs() < 5., "{target}");
        assert!(before.visible(target - 210., target + 210.).len() < 32);
        frame(650., Some(901));
        assert!(!std::sync::Arc::ptr_eq(&before, &layout()));
    }

    #[test]
    fn untimed_playback_keeps_manual_scroll_correction() {
        let ctx = Context::default();
        let lyrics: Vec<_> = (0..36)
            .map(|index| Lyric {
                time: None,
                text: format!("Vers {index:02}"),
            })
            .collect();
        let mut reference = None;
        let mut frame = |line, events| {
            let mut result = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760.0, 450.0))),
                    events,
                    predicted_dt: 0.1,
                    ..Default::default()
                },
                |ui| {
                    let output =
                        lyrics_view(ui, &lyrics, None, Scroll::Relative { line, reference });
                    reference = output.inner;
                    result = Some((
                        output.state.offset.y,
                        reference.unwrap(),
                        output.inner_rect.center(),
                    ));
                },
            );
            result.unwrap()
        };
        let (initial, estimate, pointer) = frame(8.25, vec![]);
        assert!((initial - estimate).abs() < 0.5);
        frame(8.25, vec![egui::Event::PointerMoved(pointer)]);
        frame(
            8.25,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 140.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        for _ in 0..6 {
            frame(8.25, vec![]);
        }
        let (adjusted, same_estimate, _) = frame(8.25, vec![]);
        assert!((estimate - same_estimate).abs() < 0.5);
        assert!(adjusted < initial - 100.0);
        for line in [8.75, 10.0, 11.4] {
            let (offset, next_estimate, _) = frame(line, vec![]);
            assert!((offset - (adjusted + next_estimate - estimate)).abs() < 1.0);
            assert!(offset < next_estimate - 100.0);
        }
    }

    #[test]
    fn karaoke_overlay_shows_the_current_verse_among_other_large_verses() {
        let ctx = Context::default();
        super::super::appearance::apply(&ctx, super::super::appearance::Palette::RUMBY);
        let lyrics: Vec<_> = (0..28)
            .map(|index| Lyric {
                time: Some(index as f64 * 4.0),
                text: format!("Vers {index:02}"),
            })
            .collect();
        let mut closed = false;
        let mut offset = 0.0;
        let mut frame = |active, center, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 560.0),
                    )),
                    events,
                    predicted_dt: 0.1,
                    ..Default::default()
                },
                |_| {
                    let modal = test_overlay(&ctx, "Titre testé", false, Stage::default(), |ui| {
                        meters::with_timeline(ui, [0.0; 2], |ui| {
                            super::super::view::timeline(ui, &mut 42.0, 100.0, true, &[]);
                        });
                        ui.add_space(8.0);
                        let output = lyrics_view(
                            ui,
                            &lyrics,
                            active,
                            Scroll::Center(center, ScrollAnimation::none()),
                        );
                        assert!(output.inner_rect.height() > 265.0);
                        // The lyrics can overlap both light rigs, even when scrolling.
                        assert!((output.inner_rect.width() - (900.0 * 0.88 - 44.0)).abs() < 1.0);
                        offset = output.state.offset.y;
                    });
                    closed = modal.should_close();
                },
            )
        };
        frame(Some(6), Some(6), vec![]);
        frame(Some(6), Some(6), vec![]);
        let output = frame(Some(6), None, vec![]);
        let visible: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape
                    && text.visual_bounding_rect().intersects(shape.clip_rect)
                    && text.galley.text().starts_with("Vers ")
                {
                    return Some(text);
                }
                None
            })
            .collect();
        for expected in ["Vers 05", "Vers 06", "Vers 07"] {
            assert!(
                visible.iter().any(|text| text.galley.text() == expected),
                "{expected}"
            );
        }
        for text in visible {
            let format = &text.galley.job.sections[0].format;
            assert!((19.0..19.5).contains(&format.font_id.size));
            assert_eq!(format.color.a(), 255);
        }
        let style = ctx.global_style();
        let window = ctx.content_rect();
        let pane_fill = style.visuals.window_fill().gamma_multiply(0.84);
        let fills: Vec<_> = output
            .shapes
            .iter()
            .flat_map(|entry| match &entry.shape {
                Shape::Vec(shapes) => shapes.as_slice(),
                shape => std::slice::from_ref(shape),
            })
            .filter_map(|shape| match shape {
                Shape::Rect(rect)
                    if rect.fill.a() > 0
                        && rect.rect.width() > 120.0
                        && rect.rect.height() > 20.0 =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .filter(|rect| rect.blur_width == 0.0)
            .collect();
        assert_eq!(fills.len(), 2);
        assert!(
            fills
                .iter()
                .any(|rect| rect.rect == window && rect.fill == Color32::from_black_alpha(112))
        );
        let pane = fills
            .iter()
            .find(|rect| rect.fill == pane_fill)
            .expect("fond du karaoké");
        assert_eq!(pane.stroke, style.visuals.window_stroke());
        assert!(window.contains_rect(pane.rect) && pane.rect.width() < window.width());
        let meshes: Vec<_> = output
            .shapes
            .iter()
            .filter(|shape| matches!(shape.shape, Shape::Mesh(_)))
            .collect();
        // Backdrop, foreground lights, persistent crowd and two analog meters.
        assert_eq!(meshes.len(), 5);
        let fill_bounds = pane.rect.shrink(pane.stroke.width);
        let stage = Rect::from_center_size(window.center(), stage_size(window.size()) * 0.88);
        assert!(stage.center().distance(fill_bounds.center()) < 1.);
        assert!((stage.size() - fill_bounds.size()).length() < 1.);
        assert_eq!(
            meshes
                .iter()
                .filter(|shape| matches!(
                    &shape.shape, Shape::Mesh(mesh) if mesh.texture_id == egui::TextureId::default()
                        && mesh.vertices.len() > 30 && shape.clip_rect == stage
                ))
                .count(),
            2
        );
        assert_eq!(
            meshes
                .iter()
                .filter(|shape| matches!(
                    &shape.shape, Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default()
                        && shape.clip_rect == stage
                ))
                .count(),
            1
        );

        frame(Some(27), Some(27), vec![]);
        let last = frame(Some(27), None, vec![]);
        assert!(last.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text)
            if text.galley.text() == "Vers 27" && shape.clip_rect.contains(text.visual_bounding_rect().center())
        )));
        frame(
            Some(27),
            None,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(closed);
        assert!(offset > 0.0);
    }
}
