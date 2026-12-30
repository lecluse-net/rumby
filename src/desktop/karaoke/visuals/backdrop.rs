use super::{Stage, Theme, artwork_gain, atmosphere, skyline, sources};
use eframe::egui::{self, Color32, Mesh, Rect, Shape, TextureHandle, Ui, epaint::Vertex};

#[derive(Clone)]
struct Slide {
    theme: Theme,
    uhd: bool,
    texture: Option<TextureHandle>,
    sky: Option<TextureHandle>,
    windows: Option<TextureHandle>,
    since: f64,
}

fn slide_id(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::new(("karaoke-slide", viewport))
}

pub(super) fn release(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.data_mut(|d| d.remove::<Slide>(slide_id(viewport)));
}

// Keep a single slide per viewport. A late decoder must never replace a newer track.
fn texture(ui: &Ui, theme: Theme, uhd: bool) -> Option<Slide> {
    let viewport = ui.ctx().viewport_id();
    let id = slide_id(viewport);
    if let Some(slide) = ui.ctx().data(|d| d.get_temp::<Slide>(id))
        && slide.theme == theme
        && slide.uhd == uhd
    {
        return slide.texture.is_some().then_some(slide);
    }
    let bytes = theme.image(uhd)?;
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            id,
            Slide {
                theme,
                uhd,
                texture: None,
                sky: None,
                windows: None,
                since: 0.,
            },
        )
    });
    let ctx = ui.ctx().clone();
    let limit = ui.input(|i| i.max_texture_side) as u32;
    std::thread::spawn(move || {
        let Ok(mut image) = image::load_from_memory(bytes) else {
            return;
        };
        if image.width() > limit {
            image = image.thumbnail(limit, limit);
        }
        // Avoid allocating and uploading UHD textures after a switch or close.
        if !ctx.data(|d| {
            d.get_temp::<Slide>(id)
                .is_some_and(|s| s.theme == theme && s.uhd == uhd)
        }) {
            return;
        }
        let mut rgb = image.into_rgb8();
        if theme == Theme::Chanson {
            atmosphere::separate_beacon(&mut rgb);
        }
        let windows = (theme == Theme::Rap).then(|| {
            ctx.load_texture(
                "Rap windows",
                skyline::mask(&rgb),
                egui::TextureOptions::LINEAR,
            )
        });
        let sky = (theme == Theme::Chanson).then(|| {
            ctx.load_texture(
                "Paris sky",
                atmosphere::sky_mask(&rgb),
                egui::TextureOptions::LINEAR,
            )
        });
        let image =
            egui::ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], rgb.as_raw());
        let texture = ctx.load_texture(theme.label(), image, egui::TextureOptions::LINEAR);
        let since = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            if d.get_temp::<Slide>(id)
                .is_some_and(|s| s.theme == theme && s.uhd == uhd)
            {
                d.insert_temp(
                    id,
                    Slide {
                        theme,
                        uhd,
                        texture: Some(texture),
                        sky,
                        windows,
                        since,
                    },
                );
            }
        });
        ctx.request_repaint_of(viewport);
    });
    None
}

// Some previews are rounded to whole pixels (e.g. 1672 × 941). Use a
// single scale for both axes and the same projection for all light masks.
fn artwork_rect(bounds: Rect, pixels: egui::Vec2) -> Rect {
    let scale = (bounds.width() / pixels.x).max(bounds.height() / pixels.y);
    Rect::from_center_size(bounds.center(), pixels * scale)
}

pub(super) fn paint(ui: &Ui, bounds: Rect, theme: Theme, stage: &Stage) {
    let uhd = ui.input(|i| i.max_texture_side >= 3840)
        && bounds.width() * ui.ctx().pixels_per_point() > 1672.;
    let Some(slide) = texture(ui, theme, uhd) else {
        return;
    };
    let tex = slide.texture.unwrap();
    let fade = ((ui.input(|i| i.time) - slide.since) / 0.30).clamp(0., 1.) as f32;
    if fade < 1. {
        ui.ctx().request_repaint();
    }
    let rect = artwork_rect(bounds, tex.size_vec2());
    let span = bounds.size() / rect.size();
    let mut mesh = Mesh::with_texture(tex.id());
    let header = (110. / bounds.height()).min(0.30);
    let columns = 32;
    for (row, (v, strength)) in [
        (0., 0.26),
        (header, 0.38),
        (header + 0.12, 0.94),
        (0.80, 0.94),
        (1., 0.66),
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..=columns {
            let u = j as f32 / columns as f32;
            let pos = egui::vec2(u, v);
            let gain = artwork_gain(theme, 2. * u - 1., stage.instrumental, strength);
            let i = mesh.vertices.len() as u32;
            mesh.vertices.push(Vertex {
                pos: bounds.min + pos * bounds.size(),
                uv: egui::pos2(0.5, 0.5) + (pos - egui::Vec2::splat(0.5)) * span,
                color: Color32::WHITE.gamma_multiply(fade * gain),
            });
            if row > 0 && j > 0 {
                mesh.add_triangle(i - columns - 2, i - columns - 1, i);
                mesh.add_triangle(i - columns - 2, i, i - 1);
            }
        }
    }
    let glow = sources::illuminate(&mut mesh, rect, theme, stage, bounds, fade);
    let painter = ui.painter_at(bounds);
    painter.add(Shape::mesh(mesh));
    if let Some(windows) = slide.windows {
        painter.add(Shape::mesh(skyline::unlit(windows.id(), rect, stage, fade)));
    }
    atmosphere::smoke(ui, theme, rect, bounds, stage, fade);
    if theme == Theme::Metal {
        atmosphere::metal::paint(ui, rect, bounds, stage, fade, true);
    }
    if let Some(mask) = slide.sky {
        painter.add(Shape::mesh(atmosphere::beacon(
            &mask, rect, bounds, stage, fade,
        )));
    }
    if !glow.is_empty() {
        painter.add(Shape::mesh(glow));
    }
}

#[test]
fn artwork_preserves_square_pixels_and_center_on_resize() {
    for size in [egui::vec2(1672., 941.), egui::vec2(3840., 2160.)] {
        for viewport in [
            egui::vec2(800., 600.),
            egui::vec2(2560., 1080.),
            egui::vec2(1365., 767.),
        ] {
            let bounds =
                Rect::from_min_size(egui::pos2(31., 47.), super::super::stage_size(viewport));
            let photo = artwork_rect(bounds, size);
            let scale = photo.size() / size;
            assert!((scale.x - scale.y).abs() < 1e-6);
            assert!(photo.center().distance(bounds.center()) < 0.001);
            assert!(photo.expand(0.001).contains_rect(bounds));
            assert!((photo.size() - bounds.size()).length() < 1.);
        }
    }
}

#[test]
fn every_embedded_slide_decodes() {
    let mut count = 0;
    for theme in Theme::ALL {
        if let Some(data) = theme.image(false) {
            let image = image::load_from_memory(data).unwrap();
            assert!(image.width() >= 1600 && image.height() >= 900);
            let uhd = image::load_from_memory(theme.image(true).unwrap()).unwrap();
            assert_eq!((uhd.width(), uhd.height()), (3840, 2160));
            count += 1;
        }
    }
    assert_eq!(count, 15);
}

#[test]
fn cathedral_uses_uhd_when_the_renderer_supports_it() {
    use std::time::{Duration, Instant};
    let ctx = egui::Context::default();
    for (limit, size) in [(4096, [3840, 2160]), (2048, [1672, 941])] {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let mut ready = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    max_texture_side: Some(limit),
                    ..Default::default()
                },
                |ui| {
                    let uhd = limit >= 3840;
                    if let Some(slide) = texture(ui, Theme::Classical, uhd) {
                        let loaded = slide.texture.unwrap();
                        assert_eq!(loaded.size(), size);
                        assert_eq!(
                            loaded.id(),
                            texture(ui, Theme::Classical, uhd)
                                .unwrap()
                                .texture
                                .unwrap()
                                .id()
                        );
                        ready = true;
                    }
                },
            );
            if ready {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
