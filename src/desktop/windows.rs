use super::{
    Desktop, DesktopApp, InterfacePreferences, MIN_WINDOW_SIZE,
    controls::{Icon, IconButtonStyle, icon_button},
    i18n::tr,
};
use eframe::egui::{self, Context, Label, RichText, ViewportBuilder, ViewportId};

pub(super) fn stage_id() -> ViewportId {
    ViewportId::from_hash_of("rumby-stage")
}

impl DesktopApp {
    pub(super) fn player_windows(&self, ctx: &Context) {
        let stage = {
            let d = self.state.lock().unwrap();
            d.karaoke.open && d.interface.karaoke.detached
        };
        if stage {
            ctx.show_viewport_immediate(
                stage_id(),
                ViewportBuilder::default()
                    .with_app_id("Rumby")
                    .with_title(format!("Rumby · {}", tr("Karaoké")))
                    .with_inner_size([960., 540.])
                    .with_min_inner_size([720., 405.]),
                |ui, _| {
                    let mut d = self.state.lock().unwrap();
                    let ctx = ui.ctx();
                    if ui.input(|i| i.viewport().close_requested()) {
                        d.karaoke.toggle(ctx, true);
                    } else {
                        d.player_shortcuts(ctx);
                        d.show_karaoke(ctx);
                    }
                    if !d.karaoke.open {
                        ctx.request_repaint_of(ViewportId::ROOT)
                    }
                },
            );
        }
    }
}

const MINI_HEIGHT: f32 = 124.;
pub(super) const MINI_SIZE: [f32; 2] = [454., MINI_HEIGHT];
const MINI_MIN: [f32; 2] = [425., MINI_HEIGHT];
// egui requires a finite width to enforce a height limit.
const MINI_MAX: [f32; 2] = [32_767., MINI_HEIGHT];

pub(super) struct PendingResize {
    target: egui::Vec2,
    maximize: bool,
    fullscreen_after: bool,
    maximum: Option<egui::Vec2>,
    started: f64,
    retry_at: f64,
}

impl PendingResize {
    fn begin(ctx: &Context, target: ViewportBuilder) -> Self {
        use egui::ViewportCommand as Cmd;
        let send = |command| ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
        // On KWin an unconditional unset_fullscreen/unset_maximized can
        // restore the previous bounds *after* the requested resize.
        let (fullscreen, maximized) = ctx.input(|i| {
            (
                i.viewport().fullscreen == Some(true),
                i.viewport().maximized == Some(true),
            )
        });
        if fullscreen {
            send(Cmd::Fullscreen(false));
        }
        if maximized && target.maximized != Some(true) {
            send(Cmd::Maximized(false));
        }
        let size = target.inner_size.unwrap();
        // Lift the mini height limit before raising the standard minimum.
        if target.max_inner_size.is_none() {
            send(Cmd::MaxInnerSize(egui::Vec2::INFINITY));
        }
        send(Cmd::MinInnerSize(target.min_inner_size.unwrap()));
        send(Cmd::EnableButtons {
            close: true,
            minimized: true,
            maximize: target.maximize_button.unwrap_or(true),
        });
        send(Cmd::InnerSize(size));
        send(Cmd::WindowLevel(target.window_level.unwrap()));
        // Maximize on the next resize pass, once the standard bounds have
        // been committed as the window manager's restore size.
        let started = ctx.input(|i| i.time);
        Self {
            target: size,
            maximize: target.maximized == Some(true),
            fullscreen_after: false,
            maximum: target.max_inner_size,
            started,
            retry_at: started + 0.05,
        }
    }

    fn finished(
        &mut self,
        ctx: &Context,
        size: egui::Vec2,
        maximized: bool,
        fullscreen: bool,
    ) -> bool {
        let now = ctx.input(|i| i.time);
        let settled = !fullscreen
            && maximized == self.maximize
            && (maximized || (size - self.target).abs().max_elem() <= 1.);
        // A compositor may briefly report the requested size before sending
        // a delayed configure with the old bounds. Wait for that round trip.
        if now - self.started >= 0.8 || (settled && now - self.started >= 0.15) {
            // Let KWin leave maximized mode before constraining the height.
            if let Some(maximum) = self.maximum {
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(maximum));
            }
            return true;
        }
        // Native window managers can ignore size requests while leaving fullscreen
        // or maximized mode. Never record the previous mode's bounds during the switch.
        if !settled && now >= self.retry_at {
            self.retry_at = now + 0.05;
            if self.maximize {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            } else if !fullscreen && !maximized {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.target));
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        false
    }
}

impl InterfacePreferences {
    fn same_as_standard(&self, size: egui::Vec2) -> bool {
        (size - egui::Vec2::from(self.window_size)).abs().max_elem() <= 1.
    }

    fn remember_size(&mut self, size: egui::Vec2, maximized: bool) -> bool {
        if self.mini_player && (size.y - MINI_HEIGHT).abs() > 1. {
            return false;
        }
        let (saved, minimum) = if self.mini_player {
            (&mut self.mini_window_size, MINI_MIN)
        } else {
            (&mut self.window_size, MIN_WINDOW_SIZE)
        };
        let mut changed = !self.mini_player && self.maximized != maximized;
        if changed {
            self.maximized = maximized;
        }
        let mut size = size.round();
        if self.mini_player {
            size.y = MINI_HEIGHT;
        }
        if !maximized
            && size.is_finite()
            && size.x >= minimum[0]
            && size.y >= minimum[1]
            && *saved != [size.x, size.y]
        {
            *saved = [size.x, size.y];
            changed = true;
        }
        changed
    }

    pub(super) fn player_viewport(&self) -> ViewportBuilder {
        let (size, minimum, level) = if self.mini_player {
            // Older versions could save the standard bounds as the mini size.
            let mini = if self.same_as_standard(self.mini_window_size.into()) {
                MINI_SIZE
            } else {
                [self.mini_window_size[0], MINI_HEIGHT]
            };
            (mini, MINI_MIN, egui::WindowLevel::AlwaysOnTop)
        } else {
            (self.window_size, MIN_WINDOW_SIZE, egui::WindowLevel::Normal)
        };
        let size = egui::Vec2::from(size).max(minimum.into());
        let viewport = ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size(minimum)
            .with_maximized(!self.mini_player && self.maximized)
            .with_window_level(level);
        if self.mini_player {
            viewport
                .with_max_inner_size(MINI_MAX)
                .with_maximize_button(false)
        } else {
            viewport
        }
    }
}

impl Desktop {
    pub(super) fn remember_window_size(&mut self, ctx: &Context) {
        let (size, maximized, fullscreen, minimized) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                i.viewport_rect().size(),
                viewport
                    .maximized
                    .unwrap_or(!self.interface.mini_player && self.interface.maximized),
                viewport.fullscreen.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        if let Some(resize) = &mut self.pending_resize {
            if resize.finished(ctx, size, maximized, fullscreen) {
                if resize.fullscreen_after && !fullscreen {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                }
                self.pending_resize = None;
            }
            return;
        }
        if !fullscreen && self.interface.remember_size(size, maximized) {
            self.interface_changed(ctx);
        }
    }

    pub(super) fn fullscreen_from_mini(&mut self, ctx: &Context) {
        self.set_mini_player(ctx, false);
        // KWin restores the last committed window size when leaving fullscreen.
        if let Some(resize) = &mut self.pending_resize {
            resize.fullscreen_after = true;
        }
    }

    pub(super) fn set_mini_player(&mut self, ctx: &Context, mini: bool) {
        if self.interface.mini_player == mini {
            return;
        }
        self.interface.mini_player = mini;
        let target = self.interface.player_viewport();
        self.pending_resize = Some(PendingResize::begin(ctx, target));
        self.interface_changed(ctx);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub(super) fn mini_player(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut restore =
            !egui::Popup::is_any_open(&ctx) && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::CentralPanel::default().show_inside(ui, |ui| {
            let cover = self.cover.as_ref().unwrap_or(&self.app_icon).clone();
            let track = self.current.as_ref();
            let title = track.map_or("Rumby", |t| t.title.as_str()).to_owned();
            let artist = track.map_or("", |t| t.artist.as_str()).to_owned();
            restore |= mini_header(ui, &cover, &title, &artist, |ui| {
                self.transport_buttons(ui, &ctx, true);
            });
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 24.;
                self.transport_timeline(ui);
            });
        });
        if restore {
            self.set_mini_player(&ctx, false)
        }
        if self.playback.playing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50))
        }
    }
}

fn mini_header(
    ui: &mut egui::Ui,
    cover: &egui::TextureHandle,
    title: &str,
    artist: &str,
    controls: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut restore = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        ui.add(
            egui::Image::new(cover)
                .fit_to_exact_size(egui::Vec2::splat(80.))
                .maintain_aspect_ratio(true),
        );
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(5., 6.);
            ui.horizontal(|ui| {
                ui.set_height(42.);
                ui.vertical(|ui| {
                    ui.set_width(
                        (ui.available_width() - 32. - ui.spacing().item_spacing.x).max(0.),
                    );
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.add(Label::new(RichText::new(title).strong()).truncate())
                        .on_hover_text(title);
                    ui.add(Label::new(RichText::new(artist).weak()).truncate())
                        .on_hover_text(artist);
                });
                restore = icon_button(
                    ui,
                    Icon::Restore,
                    tr("Revenir au lecteur standard"),
                    true,
                    false,
                    IconButtonStyle::Plain,
                )
                .clicked();
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 32.;
                controls(ui);
            });
        });
    });
    restore
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Shape, Vec2};

    #[test]
    fn normal_to_mini_only_changes_bounds_and_window_level() {
        use egui::ViewportCommand as Cmd;
        let prefs = InterfacePreferences {
            mini_player: true,
            ..Default::default()
        };
        let ctx = Context::default();
        let out = ctx.run_ui(Default::default(), |_| {
            PendingResize::begin(&ctx, prefs.player_viewport());
        });
        let commands = &out.viewport_output[&ViewportId::ROOT].commands;
        assert!(
            commands
                .iter()
                .any(|cmd| matches!(cmd, Cmd::InnerSize(s) if *s == Vec2::from(MINI_SIZE)))
        );
        assert!(
            !commands
                .iter()
                .any(|cmd| matches!(cmd, Cmd::Fullscreen(_) | Cmd::Maximized(_)))
        );
    }

    #[test]
    fn mini_resize_retries_after_leaving_maximized_mode() {
        let ctx = Context::default();
        let mut resize = PendingResize {
            target: MINI_SIZE.into(),
            maximize: false,
            fullscreen_after: false,
            maximum: Some(MINI_MAX.into()),
            started: 0.,
            retry_at: 0.05,
        };
        let mut frame = |time, size, maximized, finished| {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |_| {
                    assert_eq!(resize.finished(&ctx, size, maximized, false), finished);
                },
            )
        };
        let normal = egui::vec2(1280., 800.);
        frame(0.04, normal, true, false);
        frame(0.1, MINI_SIZE.into(), false, false);
        let retry = frame(0.2, normal, false, false);
        assert!(retry.viewport_output[&ViewportId::ROOT].commands.iter().any(|cmd|
            matches!(cmd, egui::ViewportCommand::InnerSize(size) if *size == Vec2::from(MINI_SIZE))));
        let done = frame(0.3, MINI_SIZE.into(), false, true);
        assert!(done.viewport_output[&ViewportId::ROOT].commands.iter().any(|cmd|
            matches!(cmd, egui::ViewportCommand::MaxInnerSize(size) if *size == Vec2::from(MINI_MAX))));
    }

    #[test]
    fn copied_standard_size_recovers_and_cannot_overwrite_a_custom_mini_size() {
        let mut prefs = InterfacePreferences {
            window_size: [1296., 845.],
            mini_window_size: [1296., 845.],
            mini_player: true,
            ..Default::default()
        };
        assert_eq!(prefs.player_viewport().inner_size, Some(MINI_SIZE.into()));
        prefs.mini_window_size = [425., 150.];
        assert_eq!(prefs.player_viewport().inner_size, Some(MINI_MIN.into()));
        assert!(prefs.remember_size(egui::vec2(520., MINI_HEIGHT), false));
        assert!(!prefs.remember_size(egui::vec2(1296., 845.), false));
        assert_eq!(
            prefs.player_viewport().inner_size,
            Some(egui::vec2(520., MINI_HEIGHT))
        );
    }

    #[test]
    fn mini_startup_preserves_normal_geometry() {
        let mut prefs: InterfacePreferences = serde_json::from_str("{}").unwrap();
        assert!(!prefs.mini_player);
        assert_eq!(prefs.mini_window_size, MINI_SIZE);
        assert!(prefs.remember_size(egui::vec2(1500., 920.), false));
        assert!(prefs.remember_size(egui::vec2(1920., 1080.), true));
        prefs.mini_player = true;
        assert!(prefs.remember_size(egui::vec2(510., MINI_HEIGHT), false));
        assert!(!prefs.remember_size(egui::vec2(1920., 1080.), true));
        let mut saved: InterfacePreferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        let mini = saved.player_viewport();
        assert_eq!(mini.inner_size, Some(egui::vec2(510., MINI_HEIGHT)));
        assert_eq!(mini.min_inner_size, Some(MINI_MIN.into()));
        assert_eq!(mini.max_inner_size, Some(MINI_MAX.into()));
        assert_eq!(mini.maximized, Some(false));
        assert_eq!(mini.window_level, Some(egui::WindowLevel::AlwaysOnTop));
        saved.mini_player = false;
        let full = saved.player_viewport();
        assert_eq!(full.inner_size, Some([1500., 920.].into()));
        assert_eq!(full.max_inner_size, None);
        assert_eq!(full.maximized, Some(true));
        assert_eq!(full.window_level, Some(egui::WindowLevel::Normal));
    }

    #[test]
    fn mini_artwork_spans_metadata_and_controls_and_both_times_fit() {
        let ctx = Context::default();
        super::super::appearance::apply(&ctx, super::super::appearance::Palette::RUMBY);
        let art = ctx.load_texture(
            "cover",
            egui::ColorImage::filled([8, 8], egui::Color32::WHITE),
            Default::default(),
        );
        for size in [MINI_MIN, MINI_SIZE] {
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            let mut buttons = Rect::NOTHING;
            let mut slider = Rect::NOTHING;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show_inside(ui, |ui| {
                        mini_header(ui, &art, &"Titre ".repeat(40), "Artiste", |ui| {
                            for _ in 0..6 {
                                buttons |= icon_button(
                                    ui,
                                    Icon::Play,
                                    "",
                                    true,
                                    false,
                                    IconButtonStyle::Plain,
                                )
                                .rect;
                            }
                            let playlist = icon_button(
                                ui,
                                Icon::Playlist,
                                "",
                                true,
                                false,
                                IconButtonStyle::Plain,
                            )
                            .rect;
                            assert_eq!(
                                playlist.left() - buttons.right(),
                                ui.spacing().item_spacing.x
                            );
                            buttons |= playlist;
                        });
                        ui.add_space(6.);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().interact_size.y = 24.;
                            slider =
                                super::super::view::timeline(ui, &mut 75., 3723., true, &[]).rect;
                        });
                    });
                },
            );
            let text = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let cover = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r)
                        if r.brush
                            .as_ref()
                            .is_some_and(|b| b.fill_texture_id == art.id()) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(cover.size(), Vec2::splat(80.));
            assert!(
                screen.contains_rect(buttons) && cover.right() < buttons.left(),
                "{cover:?} {buttons:?}"
            );
            assert!(cover.y_range().contains(text("Artiste").center().y));
            assert!(cover.y_range().contains(buttons.center().y));
            let left = text("1:15");
            let right = text("1:02:03");
            assert!(screen.contains_rect(left) && screen.contains_rect(right));
            assert!(
                left.right() < slider.left()
                    && slider.right() < right.left()
                    && slider.top() > cover.bottom(),
                "{left:?} {slider:?} {right:?} {cover:?}"
            );
        }
    }
}
