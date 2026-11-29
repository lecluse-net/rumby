use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, Context, Frame, Id, Label, Layout, Margin, Mesh, Modal, Pos2, Rect,
    RichText, ScrollArea, Sense, Shape, Stroke, Ui, Vec2, style::ScrollAnimation,
};
use eframe::emath::GuiRounding;

use super::Desktop;
use super::appearance::{Palette, palette};
use super::library::Lyric;

#[derive(Default)]
pub(super) struct Karaoke {
    pub open: bool,
    centered: Option<(u64, usize, Vec2, bool)>,
    entered_fullscreen: bool,
    untimed_reference: Option<(u64, f32)>,
}

impl Karaoke {
    pub fn open(&mut self) {
        self.open = true;
        self.centered = None;
    }

    fn handle(&mut self, ctx: &Context, action: Action, fullscreen: bool) {
        match action {
            Action::None => {}
            Action::Fullscreen => {
                let enable = !fullscreen;
                self.entered_fullscreen = enable;
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::ROOT,
                    egui::ViewportCommand::Fullscreen(enable),
                );
            }
            Action::Close => {
                self.open = false;
                if std::mem::take(&mut self.entered_fullscreen) {
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Fullscreen(false),
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Action {
    #[default]
    None,
    Fullscreen,
    Close,
}

#[derive(Clone, Copy, Default)]
struct Stage {
    position: f64,
    progress: Option<f32>,
    levels: [f32; 2],
}

impl Stage {
    fn new(position: f64, duration: f64, levels: [f32; 2]) -> Self {
        let position = if position.is_finite() {
            position.max(0.0)
        } else {
            0.0
        };
        Self {
            position,
            progress: (duration.is_finite() && duration > 0.0)
                .then(|| (position / duration).clamp(0.0, 1.0) as f32),
            levels,
        }
    }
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
        let stage = Stage::new(
            self.playback.position(),
            self.playback.duration,
            self.playback.meters.levels(),
        );
        let cue = cue(&self.lyrics, stage.position, self.playback.duration);
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        if self.playback.playing() {
            ctx.request_repaint_after(Duration::from_millis(33));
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
            || "Karaoké".to_string(),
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
        let modal = overlay(ctx, &title, fullscreen, stage, |ui| {
            measured = !ui.is_sizing_pass();
            if self.lyrics.is_empty() {
                ui.centered_and_justified(|ui| {
                    if self.loading_details {
                        ui.spinner();
                    } else {
                        ui.label(if self.current.is_some() {
                            "Aucune parole intégrée."
                        } else {
                            "Aucun morceau en cours."
                        });
                    }
                });
            } else {
                untimed_reference = ui
                    .push_id(("karaoke-track", version), |ui| {
                        lyrics_view(ui, &self.lyrics, active, scroll).inner
                    })
                    .inner;
            }
        });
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
        self.karaoke.handle(ctx, action, fullscreen);
    }
}

fn overlay(
    ctx: &Context,
    title: &str,
    fullscreen: bool,
    stage: Stage,
    body: impl FnOnce(&mut Ui),
) -> egui::ModalResponse<Action> {
    let margin = 22;
    let window_share = if fullscreen { 0.94 } else { 0.88 };
    let size = (ctx.content_rect().size() * window_share - Vec2::splat(f32::from(margin) * 2.0))
        .max(Vec2::splat(1.0))
        .round_ui();
    let style = ctx.global_style();
    let frame = Frame::popup(&style)
        .inner_margin(Margin::same(margin))
        .fill(style.visuals.window_fill().gamma_multiply(0.84));
    Modal::new(Id::new("rumby-karaoke"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(112))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            let colors = palette(ui);
            paint_stage(ui, frame.fill_rect(ui.max_rect()), colors, stage);
            let action = ui
                .horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = ui.button("Fermer").on_hover_text("Échap").clicked();
                        let fullscreen_label = if fullscreen {
                            "Quitter le plein écran"
                        } else {
                            "Plein écran"
                        };
                        let toggle = ui.button(fullscreen_label).clicked();
                        ui.add_space(8.0);
                        level_bars(ui, colors, stage);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(RichText::new(title).strong()).truncate());
                        });
                        if close {
                            Action::Close
                        } else if toggle {
                            Action::Fullscreen
                        } else {
                            Action::None
                        }
                    })
                    .inner
                })
                .inner;
            ui.add_space(8.0);
            progress_track(ui, colors, stage.progress);
            ui.add_space(8.0);
            body(ui);
            action
        })
}

fn paint_stage(ui: &Ui, bounds: Rect, colors: Palette, stage: Stage) {
    let painter = ui.painter_at(bounds);
    let phase = stage.position as f32;
    let strength = (stage.levels[0] + stage.levels[1]) * 0.5;
    let radius = bounds.height().min(bounds.width() * 0.55);
    let intensity = if colors.dark { 0.30 } else { 0.21 };
    for (x, y, tint, speed) in [
        (0.08, 0.22, colors.link, 0.27),
        (0.91, 0.73, colors.accent, -0.34),
    ] {
        let movement = phase * speed;
        let center = egui::pos2(
            bounds.left() + bounds.width() * (x + 0.055 * movement.sin()),
            bounds.top() + bounds.height() * (y + 0.07 * movement.cos()),
        );
        let glow = tint.gamma_multiply(intensity * (0.64 + 0.36 * strength));
        painter.add(Shape::mesh(halo(
            center,
            radius * (0.84 + strength * 0.16),
            glow,
        )));
    }
    for (index, (x, y)) in [
        (0.07, 0.37),
        (0.16, 0.58),
        (0.055, 0.78),
        (0.86, 0.33),
        (0.94, 0.53),
        (0.82, 0.82),
    ]
    .into_iter()
    .enumerate()
    {
        let twinkle = (phase * 1.3 + index as f32 * 1.9).sin();
        let center = egui::pos2(
            bounds.left() + bounds.width() * x,
            bounds.top() + bounds.height() * y + 4.0 * twinkle,
        );
        let size = 2.8 + twinkle;
        let tint = if index % 2 == 0 {
            colors.link
        } else {
            colors.accent
        };
        let stroke = Stroke::new(1.0_f32, tint.gamma_multiply(0.45 + 0.15 * twinkle));
        painter.line_segment(
            [
                center - egui::vec2(size, 0.0),
                center + egui::vec2(size, 0.0),
            ],
            stroke,
        );
        painter.line_segment(
            [
                center - egui::vec2(0.0, size),
                center + egui::vec2(0.0, size),
            ],
            stroke,
        );
    }
}

fn halo(center: Pos2, radius: f32, color: Color32) -> Mesh {
    const SEGMENTS: u32 = 32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for segment in 0..=SEGMENTS {
        let angle = segment as f32 * std::f32::consts::TAU / SEGMENTS as f32;
        mesh.colored_vertex(
            center + radius * egui::vec2(angle.cos(), angle.sin()),
            Color32::TRANSPARENT,
        );
    }
    for segment in 1..=SEGMENTS {
        mesh.add_triangle(0, segment, segment + 1);
    }
    mesh
}

fn level_bars(ui: &mut Ui, colors: Palette, stage: Stage) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(48.0, 18.0), Sense::hover());
    for index in 0..9 {
        let t = index as f32 / 8.0;
        let level = egui::lerp(stage.levels[0]..=stage.levels[1], t);
        let rhythm = (stage.position as f32 * 4.0 + index as f32 * 1.4).sin();
        let height = 3.0 + level * (10.0 + 5.0 * rhythm);
        let center = egui::pos2(egui::lerp(rect.x_range().shrink(2.0), t), rect.center().y);
        let color = colors
            .link
            .lerp_to_gamma(colors.accent, t)
            .gamma_multiply(0.52 + level * 0.48);
        ui.painter().rect_filled(
            Rect::from_center_size(center, egui::vec2(3.0, height)),
            2.0,
            color,
        );
    }
}

fn progress_track(ui: &mut Ui, colors: Palette, progress: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, colors.border.gamma_multiply(0.55));
    if let Some(progress) = progress.filter(|&value| value > 0.0) {
        let x = egui::lerp(rect.x_range(), progress);
        let mut mesh = Mesh::default();
        for (px, color) in [
            (rect.left(), colors.link),
            (x, colors.link.lerp_to_gamma(colors.accent, progress)),
        ] {
            mesh.colored_vertex(egui::pos2(px, rect.top()), color);
            mesh.colored_vertex(egui::pos2(px, rect.bottom()), color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(Shape::mesh(mesh));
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
    let window_width = ui.ctx().content_rect().width();
    let font_size = (REFERENCE_FONT_SIZE * window_width / REFERENCE_WIDTH).max(1.0);
    let padding = ((ui.available_height() - font_size * 1.4) * 0.5).max(0.0);
    let colors = palette(ui);
    let animated = matches!(scroll, Scroll::Center(_, animation) if animation.duration.max > 0.0);
    ScrollArea::vertical()
        .id_salt("karaoke-lyrics")
        .auto_shrink([false, false])
        .animated(animated)
        .show_viewport(ui, |ui, viewport| {
            let origin = ui.max_rect().top();
            let relative_line = match scroll {
                Scroll::Relative { line, .. } => Some(line as usize),
                Scroll::Center(..) => None,
            };
            let mut centers = [None; 2];
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = (font_size * 0.48).round_ui();
                ui.add_space(padding);
                for (index, lyric) in lyrics.iter().enumerate() {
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
                    if let Scroll::Center(Some(center), animation) = scroll
                        && center == index
                    {
                        label.scroll_to_me_animation(Some(Align::Center), animation);
                        ui.ctx().request_repaint();
                    }
                    if let Some(row) = relative_line
                        && let Some(slot) = index
                            .checked_sub(row)
                            .and_then(|index| centers.get_mut(index))
                    {
                        *slot = Some(label.rect.center().y);
                    }
                }
                ui.add_space(padding);
            });
            let Scroll::Relative { line, reference } = scroll else {
                return None;
            };
            let first = centers[0]?;
            let center = egui::lerp(first..=centers[1].unwrap_or(first), line.fract());
            let estimate = (center - origin - viewport.height() * 0.5).max(0.0);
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
    use super::*;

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
                    let modal = overlay(&ctx, "Titre testé", fullscreen, Stage::default(), |_| {});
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
        let button = shown
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.text() == "Plein écran" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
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
        assert!(shown.shapes.iter().any(|shape| matches!(
            &shape.shape, Shape::Text(text) if text.galley.text() == "Quitter le plein écran"
        )));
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
                    let modal = overlay(
                        &ctx,
                        "Titre testé",
                        false,
                        Stage {
                            progress: Some(0.42),
                            ..Default::default()
                        },
                        |ui| {
                            let output = lyrics_view(
                                ui,
                                &lyrics,
                                active,
                                Scroll::Center(center, ScrollAnimation::none()),
                            );
                            assert!(output.inner_rect.height() > 360.0);
                            offset = output.state.offset.y;
                        },
                    );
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
        assert_eq!(meshes.len(), 3);
        let fill_bounds = pane.rect.shrink(pane.stroke.width);
        assert_eq!(meshes.iter().filter(|shape| matches!(
            &shape.shape, Shape::Mesh(mesh) if mesh.vertices.len() > 30 && shape.clip_rect == fill_bounds
        )).count(), 2);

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
