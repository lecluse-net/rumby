use super::Stage;
use crate::audio::SPECTRUM_BANDS;
use eframe::egui::{Color32, ColorImage, Mesh, Rect, TextureId, pos2, vec2};

// Visible window grids in rap.jpg (1672 × 941), clear of spires and foreground roofs.
// Each tuple gives the left edge, top floor, width and number of floors.
const FACADES: [(f32, f32, f32, usize); SPECTRUM_BANDS] = [
    (268., 318., 20., 10),
    (299., 330., 13., 9),
    (322., 345., 17., 7),
    (334., 281., 18., 8),
    (364., 361., 15., 8),
    (388., 333., 21., 11),
    (425., 350., 16., 8),
    (458., 365., 13., 5),
    (487., 336., 24., 7),
    (963., 345., 28., 8),
    (1016., 318., 23., 11),
    (1052., 345., 13., 7),
    (1099., 298., 32., 7),
    (1110., 359., 43., 10),
    (1177., 266., 42., 15),
    (1241., 309., 21., 10),
    (1268., 323., 24., 6),
    (1314., 310., 22., 9),
];

// Only mask bright details above the local facade brightness. The original
// texture stays untouched, including the colors of all illuminated windows.
const TOP: f32 = 260.;
const BOTTOM: f32 = 440.;

pub(super) fn mask(rgb: &image::RgbImage) -> ColorImage {
    let (w, h) = rgb.dimensions();
    let top = (TOP * h as f32 / 941.).floor() as u32;
    let bottom = (BOTTOM * h as f32 / 941.).ceil() as u32;
    let radius = (4. * w as f32 / 1672.).round().max(1.) as u32;
    let mut mask = ColorImage::filled([w as usize, (bottom - top) as usize], Color32::TRANSPARENT);
    let brightness = |x, y| {
        let [r, g, b] = rgb.get_pixel(x, y).0;
        (r as f32 + 2. * g as f32 + b as f32) / 4.
    };
    for y in top..bottom {
        for x in radius..w.saturating_sub(radius) {
            let value = brightness(x, y);
            let wall = brightness(x - radius, y)
                .min(brightness(x + radius, y))
                .min(brightness(x, y.saturating_sub(radius)))
                .min(brightness(x, (y + radius).min(h - 1)));
            let alpha = ((value - wall - 5.) / value.max(1.)).max(0.);
            mask[(x as usize, (y - top) as usize)] =
                Color32::from_black_alpha((alpha * 255.).round() as u8);
        }
    }
    mask
}

pub(super) fn unlit(texture: TextureId, rect: Rect, stage: &Stage, fade: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(texture);
    let settings = stage.show.style.settings;
    let strength =
        fade * settings.intensity.min(100) as f32 / 100. * if settings.gentle { 0.4 } else { 1. };
    let scale = rect.size() / vec2(1672., 941.);
    let uv = |x, y| pos2(x / 1672., (y - TOP) / (BOTTOM - TOP));
    for ((x, y, width, floors), level) in FACADES.into_iter().zip(stage.lights.spectrum) {
        let on = (level.clamp(0., 1.) * floors as f32).round() as usize;
        if on == floors {
            continue;
        }
        let bottom = y + (floors - on) as f32 * 8.;
        mesh.add_rect_with_uv(
            Rect::from_min_max(
                rect.min + scale * vec2(x, y),
                rect.min + scale * vec2(x + width, bottom),
            ),
            Rect::from_min_max(uv(x, y), uv(x + width, bottom)),
            Color32::WHITE.gamma_multiply(strength),
        );
    }
    mesh
}

#[test]
fn each_band_uncovers_only_its_own_floors_from_below() {
    let mut stage = Stage::default();
    let rect = Rect::from_min_size(pos2(32., 47.), vec2(1672., 941.));
    let render = |s: &Stage| unlit(TextureId::Managed(1), rect, s, 1.);
    let dark = render(&stage);
    for i in 0..SPECTRUM_BANDS {
        stage.lights.spectrum[i] = 0.5;
        let half = render(&stage);
        for (j, (before, after)) in dark
            .vertices
            .chunks_exact(4)
            .zip(half.vertices.chunks_exact(4))
            .enumerate()
        {
            if i == j {
                assert_eq!(before[0].pos, after[0].pos);
                assert!(after[3].pos.y < before[3].pos.y);
            } else {
                assert_eq!(before, after);
            }
        }
        stage.lights.spectrum[i] = 0.;
    }
    stage.lights.spectrum.fill(1.);
    assert!(render(&stage).is_empty());
}

#[test]
fn both_rap_images_have_masked_lights_in_every_band() {
    for uhd in [false, true] {
        let image = image::load_from_memory(super::Theme::Rap.image(uhd).unwrap())
            .unwrap()
            .into_rgb8();
        let mask = mask(&image);
        for (x, y, w, floors) in FACADES {
            let px = |x: f32| (x / 1672. * mask.width() as f32) as usize;
            let py = |y: f32| ((y - TOP) / (BOTTOM - TOP) * mask.height() as f32) as usize;
            let bright = (py(y)..py(y + 8. * floors as f32))
                .any(|row| (px(x)..px(x + w)).any(|col| mask[(col, row)].a() > 80));
            assert!(bright, "No window at x={x}, uhd={uhd}");
        }
    }
}
