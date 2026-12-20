use crate::desktop::i18n::tr;
use eframe::egui::{
    self, ColorImage, Context, Frame, Rect, TextureHandle, TextureOptions, Ui, Vec2,
};

use super::library::Artwork;
use super::{Desktop, DesktopApp, Message, appearance::palette};

#[derive(Clone)]
pub(super) struct ArtworkWindow {
    title: String,
    image: TextureHandle,
}

fn viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("rumby-artwork")
}

pub(super) fn paint_fit(ui: &Ui, bounds: Rect, image: &TextureHandle) {
    let size = image.size_vec2();
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    ui.painter().image(
        image.id(),
        Rect::from_center_size(bounds.center(), size * scale),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

impl Desktop {
    pub(super) fn open_artwork(
        &mut self,
        title: String,
        image: TextureHandle,
        artwork: Option<Artwork>,
        ctx: &Context,
    ) {
        self.artwork_version += 1;
        let version = self.artwork_version;
        if self.artwork_window.is_some() {
            ctx.send_viewport_cmd_to(viewport(), egui::ViewportCommand::Focus);
        }
        let can_enlarge = image.size().into_iter().max().unwrap_or(0) < 2048;
        self.artwork_window = Some(ArtworkWindow { title, image });
        if let Some(artwork) = artwork.filter(|_| can_enlarge) {
            let server = self.server.clone();
            let fallback = self.artwork_fallback(&artwork);
            self.background(ctx, move || {
                Message::LargeCover(version, artwork.large(server.as_ref(), fallback.as_ref()))
            });
        }
    }

    pub(super) fn finish_artwork(
        &mut self,
        version: u64,
        image: Option<ColorImage>,
        ctx: &Context,
    ) {
        if version == self.artwork_version
            && let (Some(window), Some(image)) = (&mut self.artwork_window, image)
            && image.size.into_iter().max() > window.image.size().into_iter().max()
        {
            window.image =
                ctx.load_texture(tr("Illustration en grand"), image, TextureOptions::LINEAR);
        }
    }

    fn artwork_fallback(&self, artwork: &Artwork) -> Option<super::library::CoverKey> {
        let Artwork::Emby(key) = artwork else {
            return None;
        };
        self.catalog.as_ref()?.cover_fallback(key)
    }

    pub(super) fn enhance_playing_cover(&mut self, size: f32, ctx: &Context) {
        if self.requested_playing_cover || size < 320.0 {
            return;
        }
        if let (Some(artwork), Some(cover)) = (&self.playing_artwork, &self.cover)
            && (cover.size()[0].max(cover.size()[1]) as f32) < size * ctx.pixels_per_point()
        {
            self.requested_playing_cover = true;
            let version = self.detail_version;
            let artwork = artwork.clone();
            let server = self.server.clone();
            let fallback = self.artwork_fallback(&artwork);
            self.background(ctx, move || {
                Message::PlayingCover(version, artwork.large(server.as_ref(), fallback.as_ref()))
            });
        }
    }
}

impl DesktopApp {
    pub(super) fn show_artwork_window(&self, ctx: &Context) {
        let window = self.state.lock().unwrap().artwork_window.clone();
        let Some(window) = window else {
            return;
        };
        let available = ctx
            .input(|input| input.viewport().monitor_size)
            .unwrap_or(Vec2::splat(900.0));
        let side = (available.x.min(available.y) * 0.85).clamp(280.0, 900.0);
        let close = ctx.show_viewport_immediate(
            viewport(),
            egui::ViewportBuilder::default()
                .with_app_id("Rumby")
                .with_title(format!("{} · Rumby", window.title))
                .with_inner_size([side, side])
                .with_min_inner_size([160.0, 160.0]),
            |ui, _| {
                if ui.input(|input| {
                    input.viewport().close_requested() || input.key_pressed(egui::Key::Escape)
                }) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    return true;
                }
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(palette(ui).background))
                    .show_inside(ui, |ui| {
                        paint_fit(ui, ui.available_rect_before_wrap(), &window.image);
                    });
                false
            },
        );
        if close {
            self.state.lock().unwrap().artwork_window = None;
        }
    }
}
