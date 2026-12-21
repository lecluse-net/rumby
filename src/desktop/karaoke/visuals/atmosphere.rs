pub(super) mod metal;

use super::{Stage, Theme, backdrop_gain};
use eframe::egui::{
    self, Color32, Mesh, Rect, TextureHandle, Ui, Vec2, epaint::Vertex, pos2, vec2,
};
use std::f32::consts::TAU;

fn power(stage: &Stage, fade: f32) -> f32 {
    let settings = stage.show.style.settings;
    fade * stage.show.envelope.unwrap_or(1.)
        * (settings.intensity.min(100) as f32 * 0.01)
        * if settings.gentle { 0.4 } else { 1. }
}

// Separate the short, painted light streak from the night sky once during
// decoding. Interpolate sky on either side of the streak, preserving the
// antenna, lantern, leaves and tower. The original JPEG stays untouched.
pub(super) fn separate_beacon(rgb: &mut image::RgbImage) {
    let (w, h) = rgb.dimensions();
    let scale = h as f32 / 540.;
    for x in w * 3 / 4..w {
        let dx = x as f32 * 960. / w as f32 - 864.5;
        let y = (178. - 0.204 * dx) * scale;
        let r = (8. + dx.abs() * 0.16) * scale;
        let a = (y - r).max(0.) as u32;
        let b = ((y + r) as u32).min(h - 1);
        let top = rgb.get_pixel(x, a).0;
        let bottom = rgb.get_pixel(x, b).0;
        if top[2] <= top[0] || bottom[2] <= bottom[0] {
            continue;
        }
        for j in a..b {
            let pixel = rgb.get_pixel_mut(x, j);
            let [red, green, blue] = pixel.0;
            let sky = (blue.saturating_sub(red.max(green)) as f32 / 16.).min(1.);
            let weight = sky * (1. - dx.abs() / 144.).max(0.);
            let t = (j - a) as f32 / (b - a) as f32;
            for k in 0..3 {
                let base = egui::lerp(top[k] as f32..=bottom[k] as f32, t);
                let current = pixel[k] as f32;
                pixel[k] = egui::lerp(current..=current.min(base), weight) as u8;
            }
        }
    }
}

// A sky matte is enough to put the revolving light behind the ironwork,
// foliage, rooftops and tower. Only the upper half needs a texture.
pub(super) fn sky_mask(rgb: &image::RgbImage) -> egui::ColorImage {
    let step = rgb.width().div_ceil(1920);
    let w = rgb.width().div_ceil(step);
    let h = (rgb.height() / 2).div_ceil(step);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = rgb.get_pixel(x * step, y * step).0;
            let sky = (b.saturating_sub(r.max(g)) as f32 - 5.) / 18.;
            let horizon = ((0.98 - y as f32 / h as f32) * 13.).clamp(0., 1.);
            pixels.push(Color32::from_gray(
                (255. * horizon * sky.clamp(0., 1.)) as u8,
            ));
        }
    }
    egui::ColorImage::new([w as usize, h as usize], pixels)
}

// Project a horizontal revolution in perspective. A beam directed towards
// the viewer appears shorter and broader, with a bright flare at the summit.
pub(super) fn beacon(
    mask: &TextureHandle,
    rect: Rect,
    bounds: Rect,
    stage: &Stage,
    fade: f32,
) -> Mesh {
    let mut mesh = Mesh::with_texture(mask.id());
    let origin = vec2(3458. / 3840., 713. / 2160.);
    let angle = stage.show.seconds * TAU / 10.;
    let (depth, lateral) = angle.sin_cos();
    let flare = depth.max(0.).powi(10);
    let light = power(stage, fade)
        * super::stereo_gain(origin.x * 2. - 1., stage.levels)
        * (0.4
            + 0.45 * stage.show.warmth
            + 0.22 * stage.lights.sparkle
            + 0.24 * stage.lights.pulse);
    let tint = Color32::from_rgb_additive(168, 211, 255);
    let rows = 32;
    let cols = 12;
    for row in 0..=rows {
        let t = row as f32 / rows as f32;
        let perspective = 1. / (1. - 0.36 * depth * t);
        let center = origin + vec2(lateral * 0.56, 0.105 * depth - 0.045) * t * perspective;
        let radius = (0.008 + t * (0.14 + 0.07 * flare)) * perspective;
        for col in 0..=cols {
            let u = col as f32 * 2. / cols as f32 - 1.;
            let uv = center + vec2(0., u * radius);
            let pos = rect.min + rect.size() * uv;
            let gain = backdrop_gain(
                (pos.x - bounds.center().x) * 2. / bounds.width(),
                stage.instrumental,
            );
            let intensity = light * gain * (1. - t).powi(2) * (1. - u.abs()).powi(2);
            let i = mesh.vertices.len() as u32;
            mesh.vertices.push(Vertex {
                pos,
                uv: pos2(uv.x, uv.y * 2.),
                color: tint.gamma_multiply(intensity * 0.68),
            });
            if row > 0 && col > 0 {
                mesh.add_triangle(i - cols - 2, i - cols - 1, i);
                mesh.add_triangle(i - cols - 2, i, i - 1);
            }
        }
    }
    // A soft corona, also clipped to the sky, hides the projected edge-on turn.
    let radius = vec2(0.038, 0.068) * (0.54 + flare * 0.8 + stage.lights.pulse * 0.18);
    let base = mesh.vertices.len() as u32;
    for i in 0..=33 {
        let uv = if i == 0 {
            origin
        } else {
            origin + Vec2::angled(TAU * (i - 1) as f32 / 32.) * radius
        };
        let color = if i == 0 {
            tint.gamma_multiply(light * (0.32 + 0.65 * flare))
        } else {
            Color32::TRANSPARENT
        };
        mesh.vertices.push(Vertex {
            pos: rect.min + rect.size() * uv,
            uv: pos2(uv.x, uv.y * 2.),
            color,
        });
        if i >= 2 {
            mesh.add_triangle(base, base + i - 1, base + i);
        }
    }
    mesh
}

const SMOKE_SLOWDOWN: usize = 9;
const SMOKE_SPEED: f32 = 1. / SMOKE_SLOWDOWN as f32;
const RISE_SPEED_FACTOR: f32 = 0.70;

#[derive(Clone, Copy, Default)]
struct Burst {
    age: f32,
    strength: f32,
    alternate: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Jets {
    // A plume lasts 1.9 simulation seconds, with at least 1.9 real seconds
    // between attacks. Keep each one until its last parcel fades out.
    bursts: [Burst; SMOKE_SLOWDOWN],
    high: bool,
    kick_peak: f32,
    kick: f32,
}

impl Jets {
    pub(super) fn advance(&mut self, dt: f32, pulse: f32, drive: f32) {
        // Every kick lifts the flames, even while the smoke valves are closed.
        // Hold short transients long enough for a smooth rise at display rate.
        self.kick_peak = pulse.max(self.kick_peak * (-dt / 0.30).exp());
        self.kick += (self.kick_peak - self.kick) * (1. - (-dt / 0.065).exp());
        for burst in &mut self.bursts {
            burst.age += dt;
        }
        // Keep the valves on the musical clock while the smoke drifts more slowly.
        if pulse < 0.26 {
            self.high = false;
        } else if pulse >= 0.45 && !self.high {
            self.high = true;
            let last = self.bursts[0];
            if last.strength == 0. || last.age >= 2.8 - drive * 0.9 {
                self.bursts.rotate_right(1);
                self.bursts[0] = Burst {
                    age: 0.,
                    strength: pulse,
                    alternate: !last.alternate,
                };
            }
        }
    }

    fn paint(self, mist: &mut Mist, stage: &Stage) {
        for burst in self.bursts.into_iter().rev() {
            burst.paint(mist, stage);
        }
    }
}

impl Burst {
    fn paint(self, mist: &mut Mist, stage: &Stage) {
        let elapsed = self.age * SMOKE_SPEED;
        if self.strength == 0. || elapsed >= 1.9 {
            return;
        }
        for (side, sign) in [-1., 1.].into_iter().enumerate() {
            let tint = super::rock_color(stage.show.beats, side);
            for bank in 0..2 {
                let delay = if (bank == 0) == self.alternate {
                    0.
                } else {
                    0.16
                };
                // Each parcel leaves the same nozzle, then slows and billows out.
                for i in 0..14 {
                    let age = elapsed - delay - i as f32 * 0.026;
                    if !(0.0..1.4).contains(&age) {
                        continue;
                    }
                    let seed = i as f32 * 2.39 + bank as f32 * 4. + sign;
                    let rise = 1. - (-3.5 * age).exp();
                    let drift = age * (0.024 * seed.sin() + 0.018 * (age * 5. + seed).cos());
                    let x = 0.5 + sign * (0.32 - bank as f32 * 0.085 + drift - rise * 0.032);
                    let y = 0.792
                        - RISE_SPEED_FACTOR
                            * rise
                            * (0.32 + 0.14 * self.strength + 0.035 * seed.cos());
                    let radius = vec2(0.012 + 0.032 * rise + 0.066 * age, 0.071 + 0.13 * age);
                    let opacity = (1. - age / 1.4).powi(2) * (0.87 + self.strength * 0.45);
                    let color = Color32::WHITE.lerp_to_gamma(tint, 0.25 + 0.47 * age);
                    for k in 0..3 {
                        let phase = seed + k as f32 * TAU / 3. + age * sign * 2.;
                        let offset = vec2(phase.cos(), phase.sin()) * radius * 0.32;
                        mist.puff(
                            vec2(x, y) + offset,
                            radius * 0.78,
                            color.gamma_multiply(opacity * 0.31),
                        );
                    }
                }
            }
        }
    }
}

// Composite all the vapour at floating-point precision. Only the completed
// density field is quantized and blended with the stage, once per pixel.
const WIDTH: usize = 256;
const HEIGHT: usize = 144;
const CLOUD_LOBES: usize = 22;

struct Mist {
    pixels: Vec<[f32; 4]>,
}

impl Mist {
    fn new() -> Self {
        Self {
            pixels: vec![[0.; 4]; WIDTH * HEIGHT],
        }
    }

    fn puff(&mut self, center: Vec2, radius: Vec2, color: Color32) {
        if color == Color32::TRANSPARENT {
            return;
        }
        let size = vec2(WIDTH as f32, HEIGHT as f32);
        let center = center * size - Vec2::splat(0.5);
        let radius = radius * size;
        let lo = (center - radius).ceil();
        let hi = (center + radius).ceil();
        let left = (lo.x as usize).min(WIDTH);
        let right = (hi.x as usize).min(WIDTH);
        let rgba = color.to_array().map(f32::from);
        for y in lo.y as usize..(hi.y as usize).min(HEIGHT) {
            let row = &mut self.pixels[y * WIDTH + left..y * WIDTH + right];
            let dy = (y as f32 - center.y) / radius.y;
            let rest = 1. - dy * dy;
            for (i, pixel) in row.iter_mut().enumerate() {
                let dx = ((left + i) as f32 - center.x) / radius.x;
                let density = (rest - dx * dx).max(0.).powi(3);
                let transmission = 1. - density * rgba[3] / 255.;
                for c in 0..4 {
                    pixel[c] = pixel[c] * transmission + rgba[c] * density;
                }
            }
        }
    }

    fn image(self, rect: Rect, bounds: Rect, theme: Theme, stage: &Stage) -> egui::ColorImage {
        let (floor, limit, opacity) = match theme {
            Theme::Classical => (NAVE_CENTER + 0.15 * NAVE_HEIGHT, 0.51, 0.80),
            Theme::Metal => (0.744, 0.50, 1.),
            _ => (0.796, 0.37, 1.),
        };
        let gain = std::array::from_fn::<_, WIDTH, _>(|x| {
            let u = (x as f32 + 0.5) / WIDTH as f32;
            let pan = (rect.left() + rect.width() * u - bounds.center().x) * 2. / bounds.width();
            let gain = opacity
                * backdrop_gain(pan, stage.instrumental)
                * ((limit - (u - 0.5).abs()) * 24.).clamp(0., 1.);
            // Only the two corner jets emit smoke below the back of the stage.
            let corner = if theme == Theme::Metal {
                ((pan.abs() - 0.72) / 0.16).clamp(0., 1.)
            } else {
                0.
            };
            (gain, corner)
        });
        let mut pixels = Vec::with_capacity(WIDTH * HEIGHT);
        for (y, row) in self.pixels.chunks_exact(WIDTH).enumerate() {
            let clip = ((floor - (y as f32 + 0.5) / HEIGHT as f32) * 40.).clamp(0., 1.);
            for (x, pixel) in row.iter().enumerate() {
                let [r, g, b, a] =
                    pixel.map(|v| (v * gain[x].0 * clip.max(gain[x].1)).round() as u8);
                pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
            }
        }
        egui::ColorImage::new([WIDTH, HEIGHT], pixels)
    }

    fn cloud(&mut self, center: Vec2, radius: Vec2, seed: f32, time: f32, color: Color32) {
        // A broad core and independently circulating lobes at two scales.
        self.puff(center, radius, color.gamma_multiply(0.22));
        for k in 0..CLOUD_LOBES {
            let phase = seed + k as f32 * 2.39996;
            let turn = time * (0.6 + 0.38 * phase.sin()) + phase;
            let offset = vec2(
                0.58 * phase.cos() + 0.20 * turn.sin(),
                0.39 * (phase * 1.7).sin() + 0.23 * turn.cos(),
            );
            let size = 0.39 + 0.12 * (phase * 3.1).cos() + 0.07 * turn.sin();
            let lobe = center + offset * radius;
            self.puff(lobe, radius * size, color.gamma_multiply(0.42));
            let curl = Vec2::angled(turn * 1.6 + phase) * size * 0.52;
            self.puff(
                lobe + radius * curl,
                radius * size * 0.58,
                color.gamma_multiply(0.28),
            );
        }
    }
}

const NAVE_CENTER: f32 = 1. - 0.8 / 3.;
const NAVE_HEIGHT: f32 = 1.30;

// Long, overlapping banks of incense rise from the aisle floor. Use the
// playback clock alone so a loud passage never accelerates the clouds.
fn nave_mist(mist: &mut Mist, stage: &Stage) {
    let time = stage.show.seconds
        * if stage.show.style.settings.gentle {
            0.5
        } else {
            1.
        };
    // Stagger the rising wisps across the nave. Adjacent wisps have unrelated
    // heights, widths and phases, so their gaps open and close independently.
    const WISPS: usize = 19;
    for i in 0..WISPS {
        let phase = i as f32 * 2.39996;
        let seed = phase + 1.73;
        let age = (time / (86. * NAVE_HEIGHT) + (i as f32 + 0.5) / WISPS as f32).fract();
        let x = 0.055 + 0.89 * (0.5 + phase / TAU).fract();
        let drift = 0.057 * (time * 0.154 + age * 1.6).sin()
            + 0.043 * (time * (0.078 + 0.027 * seed.sin()) + seed).sin();
        let center = vec2(x + drift, NAVE_CENTER + (0.5 - age) * 0.20 * NAVE_HEIGHT);
        let radius = vec2(
            0.122 + 0.042 * (1.7 * seed).cos() + 0.02 * age,
            (0.073 + 0.026 * (0.8 * seed).sin() + 0.018 * age) * NAVE_HEIGHT,
        );
        let opacity =
            (age * TAU * 0.5).sin().sqrt() * (0.68 + 0.23 * (seed * 1.3 + time * 0.056).sin());
        let tint = Color32::from_rgb(183, 207, 250).lerp_to_gamma(
            Color32::from_rgb(255, 215, 164),
            (((center.y - NAVE_CENTER) / NAVE_HEIGHT + 0.04) * 6.).clamp(0., 1.),
        );
        mist.cloud(
            center,
            radius,
            seed,
            time * 0.29,
            tint.gamma_multiply(opacity),
        );
    }
    // Broad, gently winding gaps. Precompute horizontal variation once per
    // column so the soft edges need neither per-pixel noise nor a tiled texture.
    let air = std::array::from_fn::<_, WIDTH, _>(|x| {
        let u = x as f32 / WIDTH as f32;
        (u * 25. + 1.15 * (u * 11. + time * 0.09).sin() - time * 0.14).sin()
            + 0.48 * (u * 43. + time * 0.19).cos()
    });
    for (y, row) in mist.pixels.chunks_exact_mut(WIDTH).enumerate() {
        let bend = 5. * (y as f32 * 0.15 + time * 0.12).sin();
        let offset = bend.floor() as isize;
        let fraction = bend - offset as f32;
        for (x, pixel) in row.iter_mut().enumerate() {
            let sample = |delta| air[x.saturating_add_signed(delta).min(WIDTH - 1)];
            let flow = egui::lerp(sample(offset)..=sample(offset + 1), fraction);
            let t = (0.62 + 0.58 * flow).clamp(0., 1.);
            let gain =
                (0.15 + 0.85 * t * t * (3. - 2. * t)) * (0.42 + 0.58 * (pixel[3] / 180.).min(1.));
            *pixel = pixel.map(|v| v * gain);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct SmokeFrame {
    tick: u64,
    jet: bool,
    gentle: bool,
    projection: Vec2,
}

fn smoke_id(viewport: egui::ViewportId, theme: Theme) -> egui::Id {
    egui::Id::new(("rumby-smoke", viewport, theme))
}

pub(super) fn release(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.data_mut(|d| {
        for theme in [Theme::Rock, Theme::Metal, Theme::Classical] {
            d.remove::<(SmokeFrame, TextureHandle)>(smoke_id(viewport, theme));
        }
    });
}

pub(super) fn smoke(ui: &Ui, theme: Theme, rect: Rect, bounds: Rect, stage: &Stage, fade: f32) {
    let intensity = power(stage, fade);
    if !matches!(theme, Theme::Metal | Theme::Rock | Theme::Classical) || intensity <= 0. {
        return;
    }
    // Vapour moves much more slowly than the beams. Reuse its GPU texture between
    // animation ticks, except on a new jet or a change to the user's settings.
    let rect = if theme == Theme::Classical {
        bounds
    } else {
        rect
    };
    let settings = stage.show.style.settings;
    let rate = if theme == Theme::Classical { 12. } else { 24. };
    let frame = SmokeFrame {
        tick: (stage.show.seconds * rate) as u64,
        jet: stage.show.jets.bursts[0].alternate,
        gentle: settings.gentle,
        projection: rect.size() / bounds.size(),
    };
    let key = smoke_id(ui.ctx().viewport_id(), theme);
    let cached = ui.data(|d| d.get_temp::<(SmokeFrame, TextureHandle)>(key));
    let texture = match cached {
        Some((old, texture)) if old == frame => texture,
        previous => {
            let image = build_mist(theme, stage).image(rect, bounds, theme, stage);
            let options = egui::TextureOptions::LINEAR;
            let texture = if let Some((_, mut texture)) = previous {
                texture.set(image, options);
                texture
            } else {
                ui.ctx().load_texture("rumby-smoke", image, options)
            };
            ui.data_mut(|d| d.insert_temp(key, (frame, texture.clone())));
            texture
        }
    };
    ui.painter_at(bounds).image(
        texture.id(),
        rect,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        // Keep fades and audio gain at the full display rate.
        Color32::WHITE.gamma_multiply(intensity),
    );
}

fn build_mist(theme: Theme, stage: &Stage) -> Mist {
    let metal = theme == Theme::Metal;
    let mut mist = Mist::new();
    if theme == Theme::Classical {
        nave_mist(&mut mist, stage);
        return mist;
    }
    let time = stage.show.seconds
        * SMOKE_SPEED
        * if stage.show.style.settings.gentle {
            0.5
        } else {
            1.
        };
    let rock = !metal && !stage.show.style.settings.gentle;
    let time = if rock { time * 1.85 } else { time };
    let heat = stage.show.warmth;
    let pulse = stage.lights.pulse;
    let tint = if metal {
        Color32::from_rgb(255, 87, 29)
    } else {
        Color32::from_rgb(99, 191, 255)
    };
    for side in [-1., 1.] {
        let tint = if rock {
            super::rock_color(stage.show.beats, usize::from(side > 0.))
                .lerp_to_gamma(Color32::WHITE, 0.34)
        } else {
            tint
        };
        for layer in 0..6 {
            let seed = layer as f32 * 2.39 + side * 1.31;
            let t = (time * (0.105 + 0.015 * seed.sin()) + layer as f32 / 6. + 0.19 * side)
                .rem_euclid(1.);
            let opacity = (t * std::f32::consts::PI).sin()
                * if rock {
                    0.62 + 0.65 * heat
                } else {
                    0.32 + 0.37 * heat
                };
            let radius = vec2(0.068 + 0.16 * t, 0.10 + 0.21 * t) * (0.91 + 0.11 * seed.cos());
            let center = vec2(
                if metal { 0.385 } else { 0.32 },
                if metal { 0.706 } else { 0.715 },
            );
            let dist = center.x - 0.16 * t + 0.028 * (time * 0.62 + seed).sin();
            let y = center.y - RISE_SPEED_FACTOR * t * if metal { 0.38 } else { 0.36 };
            let color = tint
                .lerp_to_gamma(Color32::from_rgb(90, 95, 116), t * 0.82)
                .gamma_multiply(opacity * (0.50 + 0.13 * pulse));
            mist.cloud(vec2(0.5 + side * dist, y), radius, seed, time * 1.2, color);
        }
    }
    if metal {
        metal::smoke(&mut mist, stage);
        if !stage.show.style.settings.gentle {
            metal::plumes(&mut mist, stage);
        }
    }
    if rock {
        stage.show.jets.paint(&mut mist, stage);
    }
    mist
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paris_beacon_passes_behind_the_lamp_and_changes_direction() {
        let mut rgb = image::load_from_memory(Theme::Chanson.image(false).unwrap())
            .unwrap()
            .into_rgb8();
        separate_beacon(&mut rgb);
        let sky = sky_mask(&rgb);
        let sample = |x: usize, y: usize| sky[(x * sky.width() / 960, y * sky.height() / 270)].r();
        assert!(sample(900, 178) < 20);
        assert!(sample(876, 178) > 140);
        assert!(sample(921, 178) > 140);
        let ctx = egui::Context::default();
        let mask = ctx.load_texture("sky", sky, Default::default());
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            instrumental: 1.,
            ..Default::default()
        };
        for t in [0., 2.5, 5., 7.5, 10.] {
            stage.show.seconds = t;
            let mesh = beacon(&mask, bounds, bounds, &stage, 1.);
            assert!(mesh.is_valid() && mesh.vertices.iter().all(|v| v.pos.is_finite()));
            let lit = mesh.vertices.iter().filter(|v| v.color.b() > 1);
            if t == 5. {
                assert!(lit.clone().any(|v| v.pos.x < 640.));
            }
            if t == 0. {
                assert!(lit.clone().any(|v| v.pos.x > 910.));
            }
        }
    }
    #[test]
    fn jets_need_a_fresh_attack_after_the_previous_burst() {
        let mut jets = Jets::default();
        jets.advance(0., 0.8, 0.9);
        jets.advance(0.3, 0., 0.9);
        jets.advance(0.2, 0.9, 0.9);
        assert_eq!(jets.bursts[0].age, 0.5);
        jets.advance(3., 0.9, 0.9);
        assert_eq!(jets.bursts[0].age, 3.5);
        jets.advance(0.1, 0., 0.9);
        jets.advance(0.1, 0.9, 0.9);
        assert_eq!(jets.bursts[0].age, 0.);
        assert!(!jets.bursts[0].alternate);
    }

    fn smoke_pixels(
        ctx: &egui::Context,
        theme: Theme,
        stage: &Stage,
        bounds: Rect,
    ) -> Vec<Color32> {
        let out = ctx.run_ui(Default::default(), |ui| {
            smoke(ui, theme, bounds, bounds, stage, 1.)
        });
        let mut images = out
            .textures_delta
            .set
            .into_iter()
            .filter_map(|(_, update)| {
                let egui::ImageData::Color(image) = update.image;
                (image.size == [WIDTH, HEIGHT]).then(|| image.pixels.clone())
            });
        let result = images.next().unwrap_or_default();
        assert!(images.next().is_none());
        result
    }

    #[test]
    fn smoke_uploads_follow_the_mist_clock_and_new_attacks() {
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        for (theme, expected) in [
            (Theme::Rock, 24),
            (Theme::Metal, 24),
            (Theme::Classical, 12),
        ] {
            let mut stage = Stage::default();
            let mut uploads = 0;
            for i in 0..60 {
                stage.show.seconds = i as f32 / 60.;
                uploads += usize::from(!smoke_pixels(&ctx, theme, &stage, bounds).is_empty());
            }
            assert_eq!(uploads, expected);
            assert!(smoke_pixels(&ctx, theme, &stage, bounds).is_empty());
            if theme == Theme::Rock {
                stage.show.jets.advance(0., 1., 1.);
                assert!(!smoke_pixels(&ctx, theme, &stage, bounds).is_empty());
            }
            release(&ctx, ctx.viewport_id());
            assert!(!smoke_pixels(&ctx, theme, &stage, bounds).is_empty());
            stage.show.style.settings.intensity = 0;
            assert!(smoke_pixels(&ctx, theme, &stage, bounds).is_empty());
        }
    }

    #[test]
    fn plumes_rise_then_disperse_and_respect_reduced_effects() {
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        let mut stage = Stage {
            instrumental: 1.,
            ..Default::default()
        };
        // This test advances jet ages independently of the scene clock.
        let draw = |stage: &Stage| {
            let mut stage = *stage;
            stage.show.seconds = 0.;
            let intensity = power(&stage, 1.);
            if intensity == 0. {
                return Vec::new();
            }
            build_mist(Theme::Rock, &stage)
                .image(bounds, bounds, Theme::Rock, &stage)
                .pixels
        };
        let base = draw(&stage);
        let top = |stage: &Stage| {
            let frame = draw(stage);
            let first = frame
                .iter()
                .zip(&base)
                .position(|(a, b)| a.a() > b.a().saturating_add(3))
                .unwrap();
            (first / WIDTH) as f32 * bounds.height() / HEIGHT as f32
        };
        stage.show.jets.advance(0., 1., 1.);
        let first = top(&stage);
        stage.show.jets.advance(0.3, 0., 1.);
        assert!(first - top(&stage) < 40.);
        stage.show.jets.advance(0.6, 0., 1.);
        assert!((45.0..70.0).contains(&(first - top(&stage))));
        stage.show.jets.advance(1.1, 0., 1.);
        assert!(first - top(&stage) > 90.);
        stage.show.style.settings.gentle = true;
        let mut no_jets = stage;
        no_jets.show.jets = Default::default();
        assert!(draw(&stage) == draw(&no_jets));
        stage.show.style.settings.gentle = false;
        stage.show.jets.advance(1., 1., 1.);
        assert_eq!(stage.show.jets.bursts[0].age, 0.);
        assert!(first - top(&stage) > 90.);
        stage.show.jets.advance(6., 0., 1.);
        assert!(first - top(&stage) > 90.);
        stage.show.jets.advance(12., 0., 1.);
        assert!(draw(&stage) == base);
        stage.show.style.settings.intensity = 0;
        assert!(draw(&stage).is_empty());
    }

    #[test]
    fn cathedral_wisps_leave_clear_gaps_across_the_nave() {
        for seconds in [0., 15., 46., 96., 180., 400.] {
            let mut stage = Stage::default();
            stage.show.seconds = seconds;
            let mist = build_mist(Theme::Classical, &stage);
            let mut columns = [0.; WIDTH / 8];
            for row in mist.pixels.chunks_exact(WIDTH).skip(84).take(43) {
                for (i, pixel) in row.iter().enumerate() {
                    columns[i / 8] += pixel[3] / (8. * 43.);
                }
            }
            // Require distinct dense regions separated by transparent passages.
            let mut dense = false;
            let mut groups = 0;
            for alpha in columns {
                if alpha < 50. {
                    dense = false;
                } else if alpha > 80. && !dense {
                    groups += 1;
                    dense = true;
                }
            }
            assert!(groups >= 3, "{seconds}s: {groups} groups");
        }
    }

    #[test]
    fn cathedral_clouds_drift_without_following_kicks() {
        let draw = |seconds, pulse, gentle| {
            let mut stage = Stage::default();
            stage.show.seconds = seconds;
            stage.show.style.settings.gentle = gentle;
            stage.lights.pulse = pulse;
            let mut mist = Mist::new();
            nave_mist(&mut mist, &stage);
            mist.pixels
        };
        let start = draw(0., 0., false);
        assert!(start == draw(0., 1., false));
        let next = draw(4., 0., false);
        assert!(next == draw(8., 0., true));
        let horizontal = |pixels: &[[f32; 4]]| {
            let weight = pixels.iter().map(|p| p[3]).sum::<f32>();
            pixels
                .iter()
                .enumerate()
                .map(|(i, p)| (i % WIDTH) as f32 * p[3])
                .sum::<f32>()
                / weight
        };
        assert!((horizontal(&start) - horizontal(&next)).abs() > 1.);
    }

    #[test]
    fn cathedral_mist_stays_centered_at_27_percent_above_the_bottom() {
        let ctx = egui::Context::default();
        for size in [vec2(800., 600.), vec2(1920., 1080.), vec2(2560., 1080.)] {
            let bounds = Rect::from_min_size(pos2(32., 45.), size);
            let mut stage = Stage {
                instrumental: 1.,
                ..Default::default()
            };
            for seconds in [0., 15., 46., 96., 400.] {
                stage.show.seconds = seconds;
                let image = smoke_pixels(&ctx, Theme::Classical, &stage, bounds);
                let mut weight = 0.;
                let mut height = 0.;
                for (i, pixel) in image.iter().enumerate() {
                    let alpha = pixel.a() as f32;
                    weight += alpha;
                    height += alpha * (1. - ((i / WIDTH) as f32 + 0.5) / HEIGHT as f32);
                }
                let center = height / weight;
                assert!((center - 0.26667).abs() < 0.025, "{seconds} {center}");
            }
        }
    }

    #[test]
    fn smoke_is_composited_once_and_stays_above_the_floor() {
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(pos2(0., 0.), vec2(960., 540.));
        for theme in [Theme::Rock, Theme::Metal, Theme::Classical, Theme::Jazz] {
            let mut stage = Stage::default();
            let frame = smoke_pixels(&ctx, theme, &stage, bounds);
            if theme == Theme::Jazz {
                assert!(frame.is_empty());
                continue;
            }
            let floor = if theme == Theme::Classical { 0.93 } else { 0.8 };
            assert!(frame.iter().any(|p| p.a() > 0));
            assert!(frame.iter().enumerate().all(|(i, p)| p.a() == 0
                || (i / WIDTH) as f32 / (HEIGHT as f32) < floor
                || (theme == Theme::Metal && (i % WIDTH).abs_diff(WIDTH / 2) > WIDTH / 3)));
            stage.show.seconds = 1.;
            assert!(frame != smoke_pixels(&ctx, theme, &stage, bounds));
        }
    }
}
