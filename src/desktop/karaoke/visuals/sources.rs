mod cinema;
mod fixtures;
// Coordinates in the artwork's 480 × 270 reference frame, shared by both resolutions.
use super::{Stage, Theme, artwork_gain, beam, halo, stereo_gain, stereo_level};
use eframe::egui::{Color32, Mesh, Rect, Vec2, epaint::Vertex, pos2, vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Candle,
    Lamp,
    Bulb,
    Fire,
    Neon,
    Sun,
    Moon,
    Foot,
    Glass,
    Rose,
    Reflection,
}
use Kind::*;

/// Light type, center (x, y) and horizontal and vertical radii.
#[derive(Clone, Copy)]
struct Source(Kind, f32, f32, f32, f32);

fn sources(theme: Theme) -> &'static [Source] {
    use Theme::*;
    match theme {
        Jazz => &[
            Source(Lamp, 21., 40., 14., 16.),
            Source(Lamp, 460., 40., 14., 16.),
            Source(Lamp, 29., 132., 19., 14.),
            Source(Candle, 409., 139., 6., 7.),
            Source(Candle, 8., 202., 8., 9.),
            Source(Candle, 34., 229., 12., 13.),
            Source(Candle, 466., 200., 8., 9.),
            Source(Candle, 434., 229., 12., 13.),
            Source(Reflection, 77., 211., 26., 11.),
            Source(Reflection, 412., 212., 24., 10.),
        ],
        Blues => &[
            Source(Lamp, 81., 44., 34., 20.),
            Source(Lamp, 102., 84., 7., 6.),
            Source(Lamp, 335., 69., 6., 5.),
            Source(Candle, 79., 111., 8., 10.),
            Source(Candle, 402., 140., 9., 10.),
            Source(Neon, 44., 15., 20., 10.),
            Source(Neon, 393., 21., 38., 13.),
            Source(Lamp, 446., 135., 27., 55.),
            Source(Reflection, 401., 235., 27., 31.),
        ],
        Chanson => &[
            Source(Lamp, 110., 78., 16., 20.),
            Source(Lamp, 451., 47., 20., 26.),
            Source(Lamp, 39., 86., 10., 15.),
            Source(Moon, 401., 32., 13., 13.),
            Source(Candle, 109., 186., 10., 11.),
            Source(Candle, 451., 193., 10., 11.),
            Source(Candle, 8., 238., 17., 22.),
            Source(Bulb, 432.25, 89.125, 4., 4.),
            Source(Reflection, 432., 123., 12., 28.),
            Source(Reflection, 109., 249., 19., 18.),
        ],
        Country => &[
            Source(Lamp, 45., 78., 11., 16.),
            Source(Lamp, 435., 77., 11., 16.),
            Source(Lamp, 68., 168., 9., 12.),
            Source(Lamp, 455., 226., 9., 12.),
            Source(Sun, 326., 188., 26., 14.),
            Source(Reflection, 69., 246., 25., 19.),
        ],
        Latin => &[
            Source(Lamp, 22., 95., 14., 18.),
            Source(Lamp, 70., 123., 11., 14.),
            Source(Lamp, 444., 122., 13., 16.),
            Source(Bulb, 322., 164., 5., 6.),
            Source(Reflection, 399., 251., 51., 21.),
            Source(Reflection, 113., 250., 38., 19.),
        ],
        Darkwave => &[
            Source(Moon, 78., 30., 37., 36.),
            Source(Candle, 19., 164., 12., 17.),
            Source(Candle, 48., 177., 8., 10.),
            Source(Candle, 49., 221., 15., 11.),
            Source(Candle, 459., 167., 12., 16.),
            Source(Candle, 434., 175., 10., 13.),
            Source(Candle, 426., 222., 14., 14.),
            Source(Reflection, 96., 251., 30., 18.),
            Source(Bulb, 420., 57., 10., 7.),
            Source(Bulb, 402., 69., 8., 6.),
        ],
        Folk => &[
            Source(Lamp, 82., 83., 13., 15.),
            Source(Fire, 92., 204., 24., 26.),
            Source(Bulb, 452., 159., 5., 5.),
            Source(Bulb, 439., 165., 4., 4.),
            Source(Bulb, 370., 207., 4., 4.),
            Source(Bulb, 422., 252., 5., 5.),
        ],
        Cinema => &[
            Source(Sun, 386., 47., 66., 35.),
            Source(Sun, 68., 47., 40., 18.),
            Source(Reflection, 45., 130., 28., 62.),
            Source(Reflection, 443., 119., 34., 47.),
            Source(Reflection, 69., 217., 51., 27.),
            Source(Reflection, 408., 211., 41., 22.),
        ],
        Rap => &[
            Source(Neon, 39., 65., 25., 13.),
            Source(Neon, 430., 101., 27., 11.),
            Source(Lamp, 20., 116., 9., 12.),
            Source(Lamp, 398., 132., 9., 10.),
            Source(Moon, 353., 16., 13., 13.),
            Source(Bulb, 344., 57., 5., 11.),
            Source(Reflection, 72., 225., 44., 27.),
            Source(Reflection, 417., 226., 46., 26.),
        ],
        Reggae => &[
            Source(Lamp, 54., 86., 13., 19.),
            Source(Lamp, 41., 110., 7., 9.),
            Source(Lamp, 452., 81., 13., 18.),
            Source(Lamp, 456., 111., 8., 10.),
            Source(Sun, 390., 159., 24., 15.),
            Source(Reflection, 390., 194., 20., 27.),
            Source(Candle, 39., 220., 18., 20.),
            Source(Candle, 72., 221., 14., 17.),
            Source(Candle, 415., 224., 13., 14.),
            Source(Candle, 441., 217., 18., 19.),
        ],
        World => &[
            Source(Lamp, 42., 76., 24., 26.),
            Source(Lamp, 60., 108., 9., 12.),
            Source(Lamp, 74., 89., 10., 15.),
            Source(Lamp, 443., 78., 23., 24.),
            Source(Lamp, 415., 97., 9., 12.),
            Source(Lamp, 430., 117., 8., 11.),
            Source(Candle, 114., 219., 11., 13.),
            Source(Candle, 387., 212., 9., 13.),
            Source(Candle, 6., 205., 12., 15.),
            Source(Candle, 474., 208., 12., 13.),
        ],
        Soul => &[
            Source(Lamp, 25., 88., 10., 12.),
            Source(Lamp, 455., 88., 10., 12.),
            Source(Lamp, 25., 162., 10., 12.),
            Source(Lamp, 455., 162., 10., 12.),
            Source(Foot, 80., 139., 9., 8.),
            Source(Foot, 400., 139., 9., 8.),
            Source(Foot, 78., 199., 10., 8.),
            Source(Foot, 402., 199., 10., 8.),
            Source(Reflection, 78., 227., 19., 23.),
            Source(Reflection, 402., 227., 19., 23.),
        ],
        Metal => &[
            Source(Fire, 30., 89., 20., 20.),
            Source(Fire, 37., 141., 19., 62.),
            Source(Fire, 450., 89., 20., 20.),
            Source(Fire, 444., 141., 19., 62.),
            Source(Fire, 53., 182., 42., 24.),
            Source(Fire, 427., 182., 42., 24.),
            Source(Fire, 107., 219., 21., 8.),
            Source(Fire, 373., 219., 21., 8.),
            Source(Reflection, 43., 245., 35., 21.),
            Source(Reflection, 441., 245., 35., 21.),
        ],
        Rock => &[
            Source(Reflection, 86., 238., 57., 22.),
            Source(Reflection, 398., 238., 57., 22.),
        ],
        Classical => &[
            Source(Glass, 46., 109., 15., 73.),
            Source(Glass, 74., 120., 9., 61.),
            Source(Glass, 122., 152., 6., 36.),
            Source(Glass, 161., 38., 9., 49.),
            Source(Glass, 435., 109., 15., 73.),
            Source(Glass, 406., 120., 9., 61.),
            Source(Glass, 358., 152., 6., 36.),
            Source(Glass, 319., 38., 9., 49.),
            Source(Rose, 240., 147., 26., 26.),
            Source(Candle, 23., 170., 10., 14.),
            Source(Candle, 457., 170., 10., 14.),
            Source(Candle, 64., 190., 18., 7.),
            Source(Candle, 416., 190., 18., 7.),
            Source(Candle, 118., 192., 12., 6.),
            Source(Candle, 362., 192., 12., 6.),
            Source(Reflection, 240., 234., 26., 39.),
        ],
        _ => &[],
    }
}

fn strings(theme: Theme) -> &'static [(u16, u16)] {
    match theme {
        Theme::Country => &[
            (21, 55),
            (73, 30),
            (95, 20),
            (116, 8),
            (136, 18),
            (161, 21),
            (183, 18),
            (204, 8),
            (276, 8),
            (298, 17),
            (320, 21),
            (343, 17),
            (363, 8),
            (383, 20),
            (406, 30),
            (467, 55),
        ],
        Theme::Latin => &[
            (115, 40),
            (133, 37),
            (150, 32),
            (163, 25),
            (176, 29),
            (196, 35),
            (218, 40),
            (239, 44),
            (258, 45),
            (278, 45),
            (295, 44),
            (315, 42),
            (331, 40),
            (349, 36),
            (366, 32),
            (383, 28),
            (394, 24),
            (127, 18),
            (145, 16),
            (166, 1),
            (184, 9),
            (204, 16),
            (223, 20),
            (242, 23),
            (263, 24),
            (280, 23),
            (299, 20),
            (317, 17),
            (336, 11),
        ],
        _ => &[],
    }
}

struct Scene<'a> {
    theme: Theme,
    rect: Rect,
    stage: &'a Stage,
    photo: &'a mut Mesh,
    glow: Mesh,
}

impl Scene<'_> {
    // Re-sample the original pixels with a feathered black or additive mask.
    // The filament, shade, lattice and leadwork retain their original texture.
    fn expose(&mut self, center: Vec2, radius: Vec2, amount: f32) {
        let tint = if amount < 0. {
            Color32::BLACK
        } else {
            Color32::WHITE.additive()
        };
        let base = self.photo.vertices.len() as u32;
        let uv = center / vec2(480., 270.);
        self.photo.vertices.push(Vertex {
            pos: self.rect.min + self.rect.size() * uv,
            uv: pos2(uv.x, uv.y),
            color: tint.gamma_multiply(amount.abs()),
        });
        for i in 0..=24 {
            let offset = Vec2::angled(TAU * i as f32 / 24.) * radius;
            let uv = (center + offset) / vec2(480., 270.);
            self.photo.vertices.push(Vertex {
                pos: self.rect.min + self.rect.size() * uv,
                uv: pos2(uv.x, uv.y),
                color: Color32::TRANSPARENT,
            });
            if i > 0 {
                self.photo.add_triangle(base, base + i, base + i + 1);
            }
        }
    }

    fn emit(&mut self, Source(kind, x, y, w, h): Source) {
        let p = self.rect.min + self.rect.size() * vec2(x / 480., y / 270.);
        let scale = self.rect.size() / vec2(480., 270.);
        let side = if x < 240. { 1. } else { -1. };
        let show = &self.stage.show;
        let audio = self.stage.lights;
        let pan = x / 240. - 1.;
        let level = stereo_level(pan, self.stage.levels);
        let classical = self.theme == Theme::Classical;
        let stereo = if classical {
            1.
        } else {
            stereo_gain(pan, self.stage.levels)
        };
        let bass = stereo_level(pan, audio.bass);
        let time = if classical {
            super::cathedral::phase(show)
        } else {
            show.motion
        };
        let phase = x * 0.17 + y * 0.38;
        let chase = (0.5 + 0.5 * (show.beats * TAU / 4. - x * 0.043 - y * 0.02).cos()).powi(3);
        let flicker = (time * 8.7 + phase).sin() * 0.09 + (time * 14.1 + phase * 2.).sin() * 0.05;
        let gentle = show.style.settings.gentle;
        let hit = audio.pulse;
        let slow = show.warmth;
        let high = if classical {
            stereo_level(pan, audio.treble)
        } else {
            audio.sparkle
        };
        let warm = Color32::from_rgb_additive(255, 154, 54);
        let cool = Color32::from_rgb_additive(115, 166, 255);
        let (energy, tint) = match kind {
            Candle if classical => (0.19 + 0.90 * bass + flicker * 0.68, warm),
            Reflection if classical => (0.12 + 0.95 * bass, Color32::TRANSPARENT),
            Candle => (
                0.12 + slow * 0.53 + 0.17 * high + 0.28 * hit + flicker,
                warm,
            ),
            Lamp => (
                0.05 + 0.33 * slow + 0.25 * level + 0.38 * hit + 0.12 * high,
                warm,
            ),
            Bulb => (
                0.14 + chase * (0.24 + level * 0.38) + high * 0.26 + hit * 0.26,
                warm,
            ),
            Fire => (
                0.12 + 0.35 * slow + 0.54 * hit + 0.13 * high + flicker,
                Color32::from_rgb_additive(255, 83, 12),
            ),
            Moon => (0.18 + 0.51 * slow + 0.17 * high, cool),
            Sun => (0.22 + 0.58 * slow + 0.17 * hit, warm),
            Neon => (
                level * 0.21 + high * 0.32 + hit * 0.72,
                if self.theme == Theme::Blues {
                    cool
                } else {
                    Color32::from_rgb_additive(207, 49, 255)
                },
            ),
            Foot => (0.08 + 0.34 * chase + 0.15 * level + 0.65 * hit, warm),
            Glass | Rose => (
                0.11 + 0.85 * high + 0.15 * (1. + (time + phase).cos()),
                cool,
            ),
            Reflection => (
                0.08 + 0.44 * slow + 0.36 * hit + 0.17 * high,
                Color32::TRANSPARENT,
            ),
        };
        let energy = (energy * stereo).clamp(0., 1.);
        let exposure = if gentle { 0.40 } else { 1. };
        // Preserve the glasswork and wick detail in the brightest passages.
        let response = match kind {
            Rose | Glass | Moon | Sun => 0.84,
            Lamp | Candle => 1.12,
            _ => 1.42,
        };
        self.expose(
            vec2(x, y),
            vec2(w, h) * 1.45,
            (energy - 0.44) * response * exposure,
        );
        if kind == Reflection {
            return;
        }
        let power = energy
            * exposure
            * match kind {
                Rose => 0.50,
                Candle | Lamp | Glass => 0.78,
                _ => 1.,
            };
        let radius = (w * h).sqrt() * scale.x.min(scale.y);
        halo(
            &mut self.glow,
            p,
            radius * (1.3 + energy),
            tint.gamma_multiply(power * 0.42),
        );
        if matches!(kind, Candle | Bulb | Lamp | Fire | Foot) {
            halo(
                &mut self.glow,
                p,
                radius * 0.56,
                tint.gamma_multiply(power * 0.6),
            );
        }
        let at = |x, y| self.rect.min + self.rect.size() * vec2(x / 480., y / 270.);
        match kind {
            Foot => {
                let sweep = if gentle {
                    0.
                } else {
                    (show.beats * TAU / 12. + phase).sin() * 14.
                };
                let target = at(x + side * (14. + sweep), 12.);
                let width = scale.x * (10. + 15. * hit * stereo);
                let color = warm
                    .lerp_to_gamma(show.style.palette()[usize::from(x > 240.)].additive(), 0.55);
                beam(
                    &mut self.glow,
                    p,
                    target,
                    width,
                    color.gamma_multiply(0.65 * power),
                );
                beam(
                    &mut self.glow,
                    p,
                    target,
                    width * 0.21,
                    Color32::WHITE
                        .additive()
                        .gamma_multiply((0.15 + 0.68 * high) * power),
                );
            }
            Glass | Rose => {
                // Soft fans of light through individual panes. Their tips move
                // very little, so the shafts read as daylight through glass.
                let count = if kind == Rose { 9 } else { 5 };
                for i in 0..count {
                    let u = i as f32 / (count - 1) as f32 - 0.5;
                    let shift = (time * 0.85 + phase + u * 2.).sin();
                    let (from, to) = if kind == Rose {
                        (at(x + u * 32., y), at(x + u * 115. + shift * 11., 258.))
                    } else {
                        (
                            at(x + u * w, y + u * h * 0.94),
                            at(x + side * (144. + u * 45. + shift * 18.), 224. + u * 28.),
                        )
                    };
                    let glass = match i % 4 {
                        1 => Color32::from_rgb_additive(255, 105, 154),
                        3 => Color32::from_rgb_additive(255, 204, 120),
                        _ => cool,
                    };
                    let pane = if kind == Rose {
                        stereo_gain(u, audio.treble)
                    } else {
                        1.
                    };
                    let shimmer = (0.5 + 0.5 * (time * 1.7 + phase + i as f32 * 1.2).cos()).powi(3);
                    let strength =
                        power * pane * (0.11 + 0.075 * shift + shimmer * (0.29 + 0.36 * high));
                    // Dust suspended inside the shaft catches the highest notes.
                    for k in 0..7 {
                        let seed = phase + i as f32 * 2.4 + k as f32 * 1.61;
                        let t = (seed + time * 0.025).rem_euclid(1.);
                        let drift = scale
                            * vec2(
                                (seed * 3. + time * 0.27).sin() * 5.,
                                (seed + time * 0.38).cos() * 7.,
                            );
                        let mote = from + (to - from) * t + drift;
                        let light = power * (0.14 + 0.45 * high) * (t * TAU * 0.5).sin();
                        halo(
                            &mut self.glow,
                            mote,
                            scale.x * 1.18,
                            glass.gamma_multiply(light),
                        );
                    }
                    beam(
                        &mut self.glow,
                        from,
                        to,
                        scale.x * 39.,
                        glass.gamma_multiply(strength),
                    );
                    beam(
                        &mut self.glow,
                        from,
                        to,
                        scale.x * 12.,
                        glass.gamma_multiply(strength * (0.18 + 0.57 * high)),
                    );
                }
                let pool = at(x, 229.);
                let start = self.glow.vertices.len();
                halo(
                    &mut self.glow,
                    pool,
                    scale.y * 41.,
                    cool.gamma_multiply(exposure * (0.035 + 0.25 * bass)),
                );
                for v in &mut self.glow.vertices[start..] {
                    v.pos.x = pool.x + (v.pos.x - pool.x) * 0.4;
                }
            }
            Fire if !gentle && h > 20. => {
                for i in 0..17 {
                    let seed = phase + i as f32 * 2.4;
                    let t = (seed + time * 0.39).rem_euclid(1.);
                    let ember = at(x + w * (seed * 3. + t).sin(), y - h * t * 1.8);
                    halo(
                        &mut self.glow,
                        ember,
                        scale.x * (0.8 + 1.3 * hit),
                        warm.gamma_multiply(power * (1. - t)),
                    );
                }
            }
            _ => {}
        }
    }
}

pub(super) fn illuminate(
    photo: &mut Mesh,
    rect: Rect,
    theme: Theme,
    stage: &Stage,
    bounds: Rect,
    fade: f32,
) -> Mesh {
    let power = fade
        * stage.show.envelope.unwrap_or(1.)
        * f32::from(stage.show.style.settings.intensity.min(100))
        / 100.;
    if power <= 0. {
        return Mesh::default();
    }
    let start = photo.vertices.len();
    let mut scene = Scene {
        photo,
        rect,
        theme,
        stage,
        glow: Mesh::default(),
    };
    scene.fixtures();
    if theme == Theme::Cinema {
        scene.cinema();
    }
    for &source in sources(theme) {
        scene.emit(source);
    }
    for &(x, y) in strings(theme) {
        scene.emit(Source(Bulb, x as f32, y as f32, 5., 5.));
    }
    for v in scene.photo.vertices[start..]
        .iter_mut()
        .chain(&mut scene.glow.vertices)
    {
        let x = (v.pos.x - bounds.center().x) * 2. / bounds.width();
        let header = ((v.pos.y - bounds.top()) / 110.).clamp(0.25, 1.);
        v.color = v
            .color
            .gamma_multiply(power * artwork_gain(theme, x, stage.instrumental, header));
    }
    scene.glow
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::TextureId;

    fn render(theme: Theme, stage: &Stage, bounds: Rect) -> (Mesh, Mesh) {
        let mut photo = Mesh::with_texture(TextureId::Managed(1));
        let glow = illuminate(&mut photo, bounds, theme, stage, bounds, 1.);
        (photo, glow)
    }

    #[test]
    fn all_images_dim_at_rest_and_brighten_on_music() {
        let bounds = Rect::from_min_size(pos2(32., 47.), vec2(1920., 1080.));
        let mut stage = Stage {
            instrumental: 1.,
            ..Default::default()
        };
        for &theme in Theme::ALL {
            if theme.image(false).is_none() {
                continue;
            }
            let (mut dark, glow) = render(theme, &stage, bounds);
            assert!(dark.is_valid() && glow.is_valid());
            assert!(dark.vertices.iter().any(|v| v.color.a() > 0), "{theme:?}");
            let mut active = stage;
            active.levels = [0.86; 2];
            active.show.warmth = 0.76;
            active.lights.pulse = 0.9;
            active.lights.sparkle = 0.8;
            active.lights.bass = [0.78; 2];
            active.lights.treble = [0.72; 2];
            let (lit, beams) = render(theme, &active, bounds);
            assert!(lit.is_valid() && beams.is_valid());
            assert_eq!(lit.vertices.len(), dark.vertices.len());
            assert!(lit.vertices.iter().any(|v| v.color.r() > 0), "{theme:?}");
            assert!(beams.vertices.iter().all(|v| v.pos.is_finite()));
            for (off, on) in dark.vertices.drain(..).zip(lit.vertices) {
                assert_eq!(off.pos, on.pos);
                assert!(on.color.a() <= off.color.a());
                assert!(on.color.r() >= off.color.r());
            }
        }
        stage.show.style.settings.intensity = 0;
        let (photo, glow) = render(Theme::Rock, &stage, bounds);
        assert!(photo.is_empty() && glow.is_empty());
    }

    #[test]
    fn cinema_lights_move_with_playback_and_follow_intensity() {
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            instrumental: 1.,
            ..Default::default()
        };
        let draw = |stage: &Stage| {
            let mut photo = Mesh::default();
            let mut scene = Scene {
                photo: &mut photo,
                rect: bounds,
                theme: Theme::Cinema,
                stage,
                glow: Mesh::default(),
            };
            scene.cinema();
            scene.glow
        };
        let initial = draw(&stage);
        stage.show.seconds = 1.;
        let moved = draw(&stage);
        assert!(moved.is_valid());
        for (min, max) in [(0., 190.), (190., 380.), (390., 490.)] {
            assert!(
                initial
                    .vertices
                    .iter()
                    .zip(&moved.vertices)
                    .any(|(a, b)| a.pos.y > min
                        && a.pos.y < max
                        && a.color.r() > 0
                        && a.pos.distance(b.pos) > 0.1)
            );
        }
        let energy = |mesh: &Mesh| {
            mesh.vertices
                .iter()
                .map(|v| u64::from(v.color.r()))
                .sum::<u64>()
        };
        stage.show.warmth = 0.8;
        stage.lights.pulse = 0.9;
        let active = energy(&draw(&stage));
        assert!(active > energy(&moved) * 2);
        stage.show.style.settings.gentle = true;
        assert!(energy(&draw(&stage)) < active);
        stage.show.style.settings.intensity = 0;
        assert!(render(Theme::Cinema, &stage, bounds).1.is_empty());
    }

    #[test]
    fn panning_favors_the_corresponding_sources() {
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            instrumental: 1.,
            ..Default::default()
        };
        stage.lights.pulse = 0.7;
        stage.lights.sparkle = 0.6;
        stage.show.warmth = 0.55;
        for theme in [
            Theme::Rock,
            Theme::Metal,
            Theme::Soul,
            Theme::Jazz,
            Theme::Classical,
            Theme::Cinema,
        ] {
            let energy = |mesh: Mesh| {
                let mut wings = [0_u64; 2];
                for v in mesh.vertices {
                    let x = v.pos.x - bounds.center().x;
                    if x.abs() > 160. {
                        wings[usize::from(x > 0.)] += u64::from(v.color.r())
                            + u64::from(v.color.g())
                            + u64::from(v.color.b());
                    }
                }
                wings
            };
            stage.levels = [1., 0.];
            stage.lights.bass = stage.levels;
            stage.lights.treble = stage.levels;
            let left = energy(render(theme, &stage, bounds).1);
            stage.levels = [0., 1.];
            stage.lights.bass = stage.levels;
            stage.lights.treble = stage.levels;
            let right = energy(render(theme, &stage, bounds).1);
            assert!(
                left[0] > right[0] && right[1] > left[1],
                "{theme:?}: {left:?} {right:?}"
            );
        }
        assert_eq!(stereo_gain(0., [0., 1.]), 1.);
        assert_eq!(stereo_gain(0.9, [0.7; 2]), 1.);
    }

    #[test]
    fn cathedral_candles_and_windows_follow_their_own_band_and_channel() {
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            instrumental: 1.,
            levels: [0.8; 2],
            ..Default::default()
        };
        let baseline = render(Theme::Classical, &stage, bounds).0;
        for side in 0..2 {
            stage.lights.bass = [0.; 2];
            stage.lights.treble = [0.; 2];
            stage.lights.bass[side] = 0.9;
            stage.lights.treble[1 - side] = 0.9;
            let lit = render(Theme::Classical, &stage, bounds).0;
            for &Source(kind, x, y, _, _) in sources(Theme::Classical) {
                if !matches!(kind, Glass | Candle) {
                    continue;
                }
                let center = pos2(x / 480., y / 270.);
                let sample =
                    |mesh: &Mesh| mesh.vertices.iter().find(|v| v.uv == center).unwrap().color;
                let active = if kind == Candle { side } else { 1 - side };
                if usize::from(x > 240.) == active {
                    assert!(sample(&lit).r() > sample(&baseline).r());
                } else {
                    assert_eq!(sample(&lit), sample(&baseline));
                }
            }
        }
    }

    #[test]
    fn cathedral_shafts_keep_moving_during_a_sustained_note() {
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            levels: [0.6; 2],
            instrumental: 1.,
            ..Default::default()
        };
        stage.show.warmth = 0.55;
        stage.lights.treble = [0.6; 2];
        let (first, beams) = render(Theme::Classical, &stage, bounds);
        stage.show.seconds = 4.;
        let (next, moved) = render(Theme::Classical, &stage, bounds);
        assert!(
            first
                .vertices
                .iter()
                .zip(&next.vertices)
                .all(|(a, b)| a.pos == b.pos)
        );
        assert!(
            first.vertices.iter().zip(&next.vertices).any(|(a, b)| a
                .color
                .r()
                .abs_diff(b.color.r())
                > 20)
        );
        assert!(
            beams
                .vertices
                .iter()
                .zip(&moved.vertices)
                .filter(|(a, b)| a.pos.distance(b.pos) > 10.)
                .count()
                > 100
        );
    }

    #[test]
    fn rose_follows_the_texture_and_lyrics_fade() {
        for size in [vec2(800., 600.), vec2(3840., 2160.), vec2(2200., 900.)] {
            let rect = Rect::from_min_size(pos2(16., 32.), size);
            let mut stage = Stage {
                levels: [1.; 2],
                ..Default::default()
            };
            stage.show.warmth = 0.9;
            stage.lights.treble = [0.85; 2];
            stage.lights.pulse = 1.;
            let (dim, _) = render(Theme::Classical, &stage, rect);
            stage.instrumental = 1.;
            let (bright, _) = render(Theme::Classical, &stage, rect);
            let center = bright
                .vertices
                .iter()
                .position(|v| v.uv == pos2(0.5, 147. / 270.))
                .unwrap();
            let rose = bright.vertices[center];
            assert!((rose.pos.x - rect.center().x).abs() < 0.01);
            let expected = rect.top() + rect.height() * (147. / 270.);
            assert!((rose.pos.y - expected).abs() < 0.01);
            assert!(rose.color.r() > dim.vertices[center].color.r() * 2);
            assert_eq!(bright.vertices[0].color, dim.vertices[0].color);
        }
    }
}
