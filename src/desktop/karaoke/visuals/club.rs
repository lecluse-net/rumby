//! Moving heads and their light in the air. Coordinates span -1..1 across
//! the proscenium and 0..1 from the top of the frame to the front of the pit.
use super::{Background, LIGHT_PATTERN_BEATS, Stage, halo, line, stereo_gain, strip};
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, vec2};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Mirror,
    Vault,
    Scanners,
    Sunrise,
    Curtain,
    Rosettes,
}

use Look::*;
// Different sequences of six phrases prevent a fixed pairing with the
// 32-beat festival builds and the dancers’ shorter phrases.
const PROGRAM: [Look; 18] = [
    Mirror, Scanners, Vault, Sunrise, Curtain, Rosettes, Vault, Curtain, Mirror, Rosettes,
    Scanners, Sunrise, Curtain, Scanners, Rosettes, Mirror, Sunrise, Vault,
];
pub(super) const LOOKS: usize = PROGRAM.len();

impl Look {
    fn colors(self) -> [Color32; 3] {
        let rgb = Color32::from_rgb;
        match self {
            Mirror => [rgb(102, 40, 255), rgb(252, 29, 174), rgb(255, 154, 45)],
            Vault => [rgb(29, 78, 255), rgb(200, 24, 241), rgb(132, 211, 255)],
            Scanners => [rgb(0, 255, 158), rgb(16, 123, 255), rgb(255, 16, 104)],
            Sunrise => [rgb(255, 53, 10), rgb(255, 153, 16), rgb(147, 24, 249)],
            Curtain => [rgb(0, 205, 255), rgb(56, 58, 255), rgb(242, 246, 255)],
            Rosettes => [rgb(255, 14, 92), rgb(255, 80, 30), rgb(0, 210, 239)],
        }
    }
}

pub(super) fn ease(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

pub(super) struct Club<'a> {
    pub stage: &'a Stage,
    pub frame: Rect,
    pub colors: [Color32; 3],
    pub beat: f32,
    pub energy: f32,
    pub drones: f32,
    looks: [(Look, f32); 2],
}

impl<'a> Club<'a> {
    pub(super) fn new(stage: &'a Stage, frame: Rect) -> Self {
        let show = &stage.show;
        let drones = show
            .background
            .layers()
            .into_iter()
            .filter(|(scene, _)| *scene == Background::Drones)
            .map(|(_, weight)| weight)
            .sum();
        let beat = show.beats;
        let phrase = (beat / LIGHT_PATTERN_BEATS) as usize + show.club_offset;
        let remaining = LIGHT_PATTERN_BEATS - beat % LIGHT_PATTERN_BEATS;
        let mix = ease(1. - remaining / 3.);
        let from = PROGRAM[phrase % LOOKS];
        let to = PROGRAM[(phrase + 1) % LOOKS];
        let palette = show.style.palette();
        let colors = std::array::from_fn(|i| {
            from.colors()[i]
                .lerp_to_gamma(to.colors()[i], mix)
                .lerp_to_gamma(palette[i], 0.13)
        });
        let energy = (0.50 * show.energy
            + 0.28 * show.warmth
            + 0.22 * ((show.style.bpm - 78.) / 55.).clamp(0., 1.))
        .clamp(0., 1.);
        Self {
            stage,
            frame,
            colors,
            beat,
            energy,
            drones,
            looks: [(from, 1. - mix), (to, mix)],
        }
    }

    pub(super) fn active(&self) -> bool {
        let style = self.stage.show.style;
        style.image().is_none() && !style.gentle() && !style.gothic
    }

    fn ornaments(&self) -> f32 {
        self.looks
            .iter()
            .filter(|(look, _)| *look == Rosettes)
            .map(|(_, mix)| mix)
            .sum::<f32>()
            * (1. - self.drones)
    }

    pub(super) fn focus(&self) -> f32 {
        if self.active() {
            if self.stage.show.style.festival {
                self.drones + self.ornaments()
            } else {
                self.drones
            }
        } else {
            0.
        }
    }

    pub(super) fn legacy(&self) -> f32 {
        if self.active() {
            0.22 + 0.12 * (1. - self.energy)
        } else {
            1.
        }
    }

    pub(super) fn at(&self, x: f32, y: f32) -> Pos2 {
        self.frame.center_top() + self.frame.size() * vec2(0.5 * x, y)
    }

    pub(super) fn paint(&self, mesh: &mut Mesh) {
        let start = mesh.vertices.len();
        let festival = self.stage.show.style.festival;
        self.haze(mesh);
        for sign in [-1., 1.] {
            let side = usize::from(sign > 0.);
            let level = stereo_gain(sign, self.stage.levels);
            let audio = self.stage.lights;
            let bass = audio.bass[side];
            let high = audio.treble[side];
            let power = level * (0.65 + 0.38 * self.energy + 0.20 * bass);
            // Backlight the audience in contrasting colours on either side.
            for i in 0..5 {
                let t = i as f32 * 2.4 + sign * self.beat * 0.18;
                let x = sign * (0.12 + 0.20 * i as f32 + 0.08 * t.sin());
                let p = self.at(x, 0.63 + 0.055 * t.cos());
                let hue = self.colors[(i + side) % 3];
                halo(
                    mesh,
                    p,
                    self.frame.height() * (0.29 + 0.07 * t.sin()),
                    hue.additive().gamma_multiply(power * 0.26),
                );
            }
            for (look, mix) in self.looks {
                if mix <= 0. {
                    continue;
                }
                let amp = power * mix * if festival { 0.65 } else { 1. };
                let swing = (self.beat * TAU / 8.).sin();
                let sweep = (self.beat * TAU / 16.).cos();
                let kick = audio.pulse;
                let [a, b, c] = self.colors;
                let at = |x, y| self.at(sign * x, y);
                let count = match look {
                    Mirror => 9,
                    Vault => 6,
                    Scanners => 11,
                    Sunrise => 8,
                    Curtain => 10,
                    Rosettes => 3,
                };
                for i in 0..count {
                    let u = i as f32 / (count - 1) as f32;
                    let v = u - 0.5;
                    let phase = self.beat * TAU / 4. - u * 4.6;
                    let chase = (0.5 + 0.5 * (phase + sign * 0.8).cos()).powi(4);
                    let edge = |x: f32| egui::lerp(x..=(0.52 + 0.44 * u), self.drones * 0.85);

                    // Each arrangement has its own mounts, optics and pan/tilt sequence.
                    let (origin, target, spread, tint, white) = match look {
                        Mirror => (
                            at(0.62 + v * 0.045, 0.19),
                            at(edge(0.34 + 0.94 * v + 0.28 * swing), 0.79),
                            0.022 + 0.012 * bass,
                            a.lerp_to_gamma(b, u),
                            0.48,
                        ),
                        Vault => (
                            at(0.25 + u * 0.63, 0.205 - 0.085 * u),
                            at(
                                edge(0.28 - (1. + swing * 0.65) * v + 0.21 * sweep),
                                0.77 + 0.04 * phase.sin(),
                            ),
                            0.032,
                            if i % 3 == 0 { b } else { a },
                            if i % 3 == 0 { 0.05 } else { 0.7 },
                        ),
                        Scanners => (
                            at(0.975, 0.37 + 0.13 * sign * swing),
                            at(-1.06, 0.42 + 0.37 * sweep + v * (0.54 + 0.39 * swing)),
                            0.0035 + 0.004 * bass,
                            if side == 0 { a } else { b },
                            0.17,
                        ),
                        Sunrise => (
                            at(0.18 + 0.38 * u, 0.68),
                            at(edge(0.44 + v * (1.22 + 0.46 * swing) + 0.23 * sweep), 0.015),
                            0.076 + 0.035 * chase,
                            a.lerp_to_gamma(b, u),
                            0.12,
                        ),
                        Curtain => (
                            at(0.13 + 0.82 * u, 0.17 + 0.04 * (u * TAU).cos()),
                            at(
                                edge(0.13 + 0.82 * u + 0.36 * (phase * 0.5).sin()),
                                0.82 + 0.085 * phase.cos(),
                            ),
                            0.012,
                            if i % 3 == 0 { b } else { a },
                            0.28,
                        ),
                        Rosettes => (
                            at(0.96, 0.23 + 0.17 * u),
                            at(
                                edge(0.42 + v * 0.6 + 0.30 * (phase * 0.5).sin()),
                                0.76 + 0.13 * phase.cos(),
                            ),
                            0.125,
                            [a, c, b][i],
                            0.08,
                        ),
                    };
                    let gain = amp * (0.37 + 0.62 * chase + 0.27 * kick + 0.16 * high);
                    self.shaft(
                        mesh,
                        origin,
                        target,
                        spread,
                        tint.lerp_to_gamma(Color32::WHITE, white),
                        gain,
                    );
                    if !matches!(look, Scanners | Sunrise) {
                        self.pool(
                            mesh,
                            target,
                            spread,
                            tint,
                            gain,
                            if look == Rosettes {
                                Some(phase * 0.4)
                            } else {
                                None
                            },
                        );
                    }
                    if !matches!(look, Mirror | Scanners) {
                        self.lens(mesh, origin, tint, gain);
                    }
                }
                if matches!(look, Mirror | Scanners) {
                    let p = if look == Mirror {
                        self.at(sign * 0.62, 0.19)
                    } else {
                        self.at(sign * 0.975, 0.37 + 0.13 * sign * swing)
                    };
                    self.lens(
                        mesh,
                        p,
                        if look == Scanners && side == 1 { b } else { a },
                        amp * (0.8 + high * 0.4),
                    );
                    if look == Mirror {
                        // A slotted rotating gobo splits the cone into bright islands.
                        for j in 0..52 {
                            let t = (j as f32 / 52. + self.beat / 32.).fract();
                            let angle = j as f32 * 2.39996 + self.beat * TAU / 8.;
                            let q = at(
                                0.34 + 0.28 * swing + 0.49 * angle.sin(),
                                0.79 + 0.11 * angle.cos(),
                            );
                            let spot = p + (q - p) * t;
                            let gain = (t * TAU * 0.5).sin().powi(2) * amp * (0.34 + 0.34 * high);
                            halo(
                                mesh,
                                spot,
                                self.frame.height() * (0.006 + 0.017 * t),
                                a.lerp_to_gamma(Color32::WHITE, 0.64)
                                    .additive()
                                    .gamma_multiply(gain),
                            );
                        }
                    }
                }
                if look == Vault && !festival {
                    // Faceted ceiling in perspective, lit a section at a time.
                    for i in 0..5 {
                        let u = i as f32 * 0.2;
                        let p = self.at(sign * (0.25 + 0.63 * u), 0.205 - 0.085 * u);
                        let q =
                            self.at(sign * (0.25 + 0.63 * (u + 0.2)), 0.205 - 0.085 * (u + 0.2));
                        let tip = self.at(sign * (0.1 + 1.24 * u), 0.015);
                        let chase = (0.5 + 0.5 * (self.beat * TAU / 4. - u * 5.).cos()).powi(2);
                        for (x, y) in [(p, q), (p, tip), (q, tip)] {
                            line(
                                mesh,
                                x,
                                y,
                                self.frame.height() * 0.0013,
                                c.additive().gamma_multiply(amp * (0.28 + 0.6 * chase)),
                            );
                        }
                    }
                }
                if matches!(look, Sunrise | Mirror | Scanners) {
                    for i in 0..12 {
                        let t = i as f32 / 12.;
                        let p = self.at(sign * (0.06 + t), 0.585 + 0.024 * (t * TAU).cos());
                        self.lens(
                            mesh,
                            p,
                            c,
                            amp * (0.24 + 0.7 * (self.beat * 0.78 - t * 4.).sin().powi(6)),
                        );
                    }
                }
            }
        }
        if festival {
            self.festival(mesh, self.ornaments());
        }
        // When the rig dims for the drones, retain a low wash behind the
        // dancers. Its upper edge stays below the formation.
        if self.drones > 0. {
            for (i, x) in [-0.31, 0., 0.31].into_iter().enumerate() {
                let center = self.at(x, 0.785);
                let first = mesh.vertices.len();
                halo(
                    mesh,
                    center,
                    self.frame.height() * 0.40,
                    self.colors[i].additive().gamma_multiply(0.52 * self.drones),
                );
                for v in &mut mesh.vertices[first..] {
                    v.pos.y = center.y + (v.pos.y - center.y) * 0.43;
                }
            }
        }
        // Interpolate the mask with the actual scenery crossfade, including
        // the time the drones spend travelling between their formations.
        for vertex in &mut mesh.vertices[start..] {
            let x = (vertex.pos.x - self.frame.center().x).abs() * 2. / self.frame.width();
            let y = (vertex.pos.y - self.frame.top()) / self.frame.height();
            let center = 1. - ease((x - 0.31) / 0.39);
            let lyrics = 1. - 0.87 * center * (1. - self.stage.instrumental);
            let air = 1. - 0.96 * self.drones * center * (1. - ease((y - 0.56) / 0.15));
            let controls = 0.18 + 0.82 * ease(y / 0.145);
            vertex.color = vertex.color.gamma_multiply(lyrics * air * controls);
        }
    }

    // Two scales of turbulent fog. Sample once in stage space, independently
    // of the number of moving heads or the resolution of the display.
    fn haze(&self, mesh: &mut Mesh) {
        let time = self.stage.show.seconds;
        let [a, b, c] = self.colors;
        let intensity = 0.23 + self.stage.show.warmth * 0.19;
        strip(mesh, 38, 90, |y, x| {
            let p = vec2(x * 4.5 - 0.11 * time, y * 5.7 + 0.25 * time);
            let broad = noise(p);
            let wisp = noise(p * 2.7 + vec2(broad, -broad + time * 0.26));
            let fine = noise(p * 6.4 + vec2(wisp, 1.6 * broad));
            let density = (broad * 0.52 + wisp * 0.32 + fine * 0.16).powi(2);
            let height = (1. - ((y - 0.46) * 1.95).powi(2)).max(0.) * ease((0.93 - y) / 0.3);
            let glow = 0.5 + 0.5 * (self.beat * TAU / 8. + 5. * x).sin();
            let color = a.lerp_to_gamma(b, glow).lerp_to_gamma(c, 0.42 * wisp);
            (
                self.at(x, y),
                color
                    .additive()
                    .gamma_multiply((0.20 + 1.85 * density) * height * intensity),
            )
        });
    }

    pub(super) fn lens(&self, mesh: &mut Mesh, p: Pos2, color: Color32, power: f32) {
        let r = self.frame.height() * 0.009;
        halo(
            mesh,
            p,
            10. * r,
            color.additive().gamma_multiply(0.37 * power),
        );
        halo(
            mesh,
            p,
            2.7 * r,
            color.additive().gamma_multiply(0.8 * power),
        );
        halo(
            mesh,
            p,
            1.3 * r,
            Color32::WHITE
                .additive()
                .gamma_multiply((1.9 * power).min(1.)),
        );
    }

    // Sample both the hot core and the wide penumbra. Drifting pockets of
    // vapour modulate the light along its path, independently of the beat.
    pub(super) fn shaft(
        &self,
        mesh: &mut Mesh,
        p: Pos2,
        q: Pos2,
        spread: f32,
        tint: Color32,
        energy: f32,
    ) {
        let axis = q - p;
        let normal = axis.normalized().rot90();
        let h = self.frame.height();
        let color = tint.additive();
        let time = self.stage.show.seconds;
        let core = (0.23 * spread).max(0.0012);
        let sections = 22;
        for j in 0..=sections {
            let t = j as f32 / sections as f32;
            let mid = p + axis * t;
            let uv = (mid - self.frame.min) / self.frame.size();
            let mist = 0.96
                + 0.22 * (uv.x * 29. + uv.y * 15. - time * 1.6).sin()
                + 0.19 * (uv.y * 52. - uv.x * 23. + time * 2.7).cos();
            let intensity = energy * mist * (1. - 0.54 * t) * (1. - ease((t - 0.78) / 0.22));
            let width = h * (core + spread * t);
            for (col, (offset, gain)) in [
                (-3., 0.),
                (-1., 0.17),
                (-0.49, 0.43),
                (-0.22, 0.87),
                (0., 1.16),
                (0.22, 0.87),
                (0.49, 0.43),
                (1., 0.17),
                (3., 0.),
            ]
            .into_iter()
            .enumerate()
            {
                let i = mesh.vertices.len() as u32;
                mesh.colored_vertex(
                    mid + normal * (offset * width),
                    color.gamma_multiply((gain * intensity).min(1.)),
                );
                if j > 0 && col > 0 {
                    mesh.add_triangle(i - 10, i - 9, i);
                    mesh.add_triangle(i - 10, i, i - 1);
                }
            }
        }
    }

    fn pool(
        &self,
        mesh: &mut Mesh,
        p: Pos2,
        spread: f32,
        hue: Color32,
        power: f32,
        rotation: Option<f32>,
    ) {
        let h = self.frame.height();
        let radius = h * (spread * 1.55 + 0.022);
        let tint = hue.additive();
        strip(mesh, 6, 8, |t, u| {
            let v = 2. * t - 1.;
            let gain = (1. - u * u - v * v).max(0.).powi(2);
            (
                p + vec2(u * radius, v * radius * 0.22),
                tint.gamma_multiply(gain * power * 0.62),
            )
        });
        if let Some(angle) = rotation {
            for i in 0..10 {
                let (s, c) = (angle + i as f32 * TAU / 10.).sin_cos();
                halo(
                    mesh,
                    p + vec2(s, c * 0.20) * radius * 0.64,
                    h * 0.009,
                    tint.gamma_multiply(power),
                );
            }
        }
    }
}

fn noise(p: egui::Vec2) -> f32 {
    let x = p.x.floor() as i32;
    let y = p.y.floor() as i32;
    let sample = |i: i32, j: i32| {
        let h = (i as u32).wrapping_mul(0x9E3779B9) ^ (j as u32).wrapping_mul(0x85EBCA6B);
        let v = (h ^ (h >> 16)).wrapping_mul(0x7FEB352D);
        v as f32 / u32::MAX as f32
    };
    let u = ease(p.x - x as f32);
    let row = |j| egui::lerp(sample(x, j)..=sample(x + 1, j), u);
    egui::lerp(row(y)..=row(y + 1), ease(p.y - y as f32))
}

#[cfg(test)]
mod tests {
    use super::super::{Lights, Mode, MusicTags, Style, Theme, ambience};
    use super::*;

    fn frame() -> Rect {
        Rect::from_min_size(egui::pos2(30., 15.), vec2(1280., 720.))
    }

    fn music(genre: &str, mode: Mode) -> Stage {
        let mut stage = Stage {
            levels: [0.85, 0.65],
            instrumental: 1.,
            lights: Lights {
                drive: 0.76,
                bpm: 130.,
                kick_bpm: None,
                pulse: 0.7,
                sparkle: 0.5,
                bass: [0.6, 0.8],
                treble: [0.7, 0.55],
                ..Default::default()
            },
            ..Default::default()
        };
        let tags = MusicTags {
            genre: genre.into(),
            ..Default::default()
        };
        let selection = ambience::Selection::default().select(genre, "", 1, mode);
        let style = Style::selected(
            &tags,
            None,
            stage.lights,
            selection,
            super::super::Settings {
                mode,
                ..Default::default()
            },
        );
        stage.show.style = style;
        stage.show.energy = 0.73;
        stage.show.warmth = 0.6;
        stage.show.background.current = Background::Prism;
        stage.show.background.elapsed = 4.;
        stage
    }

    #[test]
    fn festival_follows_techno_and_trance_but_respects_the_selected_theme() {
        for genre in [
            "Techno",
            "Melodic Techno",
            "Industrial Techno",
            "Trance",
            "Goa Trance",
            "Psytrance",
            "Uplifting Trance",
            "Ambient Trance",
            "Progressive Trance / Electronic",
        ] {
            for mode in [Mode::Auto, Mode::Procedural] {
                let stage = music(genre, mode);
                assert!(
                    stage.show.style.festival && Club::new(&stage, frame()).active(),
                    "{genre}"
                );
            }
        }
        for genre in ["Trance Metal", "Disco", "Jazz", "Pop", "Rock"] {
            assert!(!music(genre, Mode::Procedural).show.style.festival);
        }
        let mut stage = music("Trance", Mode::Fixed(Theme::Electro));
        assert!(!stage.show.style.festival);
        stage = music("Techno", Mode::Fixed(Theme::Rock));
        assert!(!Club::new(&stage, frame()).active());
        stage = music("Techno", Mode::Procedural);
        stage.show.style.settings.gentle = true;
        assert!(!Club::new(&stage, frame()).active());
    }

    #[test]
    fn festival_ornaments_follow_one_in_six_phrases_and_yield_to_drones() {
        let mut stage = music("Techno", Mode::Procedural);
        let mut appearances = 0;
        for offset in 0..LOOKS {
            stage.show.club_offset = offset;
            let club = Club::new(&stage, frame());
            if club.ornaments() == 1. {
                appearances += 1;
                stage.show.beats = LIGHT_PATTERN_BEATS - 1.5;
                assert_eq!(Club::new(&stage, frame()).ornaments(), 0.5);
                stage.show.beats = 0.;
                stage.show.background.current = Background::Drones;
                assert_eq!(Club::new(&stage, frame()).ornaments(), 0.);
                stage.show.background.current = Background::Prism;
            }
        }
        assert_eq!(appearances * 6, LOOKS);
    }

    #[test]
    fn all_six_looks_crossfade_and_keep_valid_geometry_on_the_drop() {
        let mut stage = music("Trance", Mode::Procedural);
        for offset in 0..LOOKS {
            stage.show.club_offset = offset;
            let first = Club::new(&stage, frame()).looks[0].0;
            for beat in [16., 32., 45.] {
                stage.show.beats = beat;
                let held = Club::new(&stage, frame());
                assert!(held.looks[0] == (first, 1.));
            }
            stage.show.beats = 46.5;
            let mid = Club::new(&stage, frame());
            assert_eq!(mid.looks[0].1, 0.5);
            assert!(mid.looks[0].0 == first && mid.looks[1].0 != first);
            let next = mid.looks[1].0;
            stage.show.beats = 48.;
            assert!(Club::new(&stage, frame()).looks[0] == (next, 1.));
            for beat in [0., 1.5, 46.5, 31.9, 32., 62.] {
                stage.show.beats = beat;
                let club = Club::new(&stage, frame());
                let mut mesh = Mesh::default();
                club.paint(&mut mesh);
                let crowd = club.audience_image(0.5);
                assert!(crowd.pixels.iter().any(|c| c.a() != 0));
                assert!(!mesh.is_empty() && mesh.is_valid());
                assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
            }
            stage.show.beats = 0.;
        }
    }

    #[test]
    fn crowd_opacity_is_applied_once_after_all_silhouettes_are_combined() {
        let stage = music("Trance", Mode::Procedural);
        let ctx = egui::Context::default();
        let club = Club::new(&stage, frame());
        let output = ctx.run_ui(Default::default(), |ui| club.audience(ui, 0.5));
        let [shape] = output.shapes.as_slice() else {
            panic!("expected a single layer for the crowd");
        };
        let egui::Shape::Mesh(mesh) = &shape.shape else {
            panic!()
        };
        assert_ne!(mesh.texture_id, egui::TextureId::default());
        assert_eq!(mesh.indices.len(), 6);
        assert!(mesh.vertices.iter().all(|v| v.color.a() == 128));
    }

    #[test]
    fn crowd_reuses_uhd_texture_until_the_next_animation_tick() {
        use super::super::super::Quality;
        let ctx = egui::Context::default();
        let mut stage = music("Techno", Mode::Procedural);
        let mut render = |quality, time: f32, width| {
            stage.show.style.settings.quality = quality;
            stage.show.seconds = time;
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, width * 9. / 16.));
            let out = ctx.run_ui(
                egui::RawInput {
                    max_texture_side: Some(4096),
                    ..Default::default()
                },
                |ui| {
                    Club::new(&stage, rect).audience(ui, 0.9);
                },
            );
            let egui::Shape::Mesh(mesh) = &out.shapes[0].shape else {
                panic!()
            };
            out.textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == mesh.texture_id)
                .map(|(_, delta)| delta.image.size())
        };
        assert_eq!(render(Quality::High, 0., 3840.), Some([3840, 1469]));
        assert_eq!(render(Quality::High, 0., 3840.), None);
        assert_eq!(render(Quality::High, 0.01, 3840.), Some([3840, 1469]));
        assert_eq!(render(Quality::Balanced, 0.01, 3840.), Some([3840, 1469]));
        assert_eq!(render(Quality::Balanced, 0.02, 3840.), None);
        assert_eq!(render(Quality::Balanced, 0.04, 3840.), Some([3840, 1469]));
        assert_eq!(render(Quality::Economy, 0., 3840.), Some([3840, 1469]));
        assert_eq!(render(Quality::Economy, 0.04, 3840.), None);
        assert_eq!(render(Quality::Economy, 0.04, 1280.), Some([1280, 490]));
    }

    #[test]
    fn crowd_stays_in_frame_during_quiet_passages_and_drone_flights() {
        let ctx = egui::Context::default();
        let mut stage = music("Techno", Mode::Procedural);
        stage.show.energy = 0.;
        stage.show.warmth = 0.;
        stage.show.style.bpm = 0.;
        stage.lights = Lights::default();
        stage.levels = [0.; 2];
        stage.show.envelope = Some(0.12);
        for beat in [0., 16., 32., 48., 64.] {
            for _ in 0..((beat - stage.show.beats) * 15.) as usize {
                stage.show.groove.advance(1. / 30., 120., 0., [0.; 2]);
            }
            stage.show.beats = beat;
            stage.show.background.current = Background::Prism;
            let crowd = Club::new(&stage, frame()).audience_image(0.5);
            stage.show.background.current = Background::Drones;
            let club = Club::new(&stage, frame());
            assert!(crowd == club.audience_image(0.5));
            let [width, height] = crowd.size;
            // The feet of all seven full-length dancers stay in the pit.
            for i in 0..7 {
                let center = ((0.115 + 0.1275 * i as f32) * width as f32) as usize;
                let half = width / 19;
                assert!(
                    crowd
                        .pixels
                        .chunks_exact(width)
                        .skip(height * 5 / 6)
                        .any(|row| row[center - half..center + half]
                            .iter()
                            .any(|c| c.a() > 200))
                );
            }
            let output = ctx.run_ui(Default::default(), |ui| club.audience(ui, 0.9));
            let egui::Shape::Mesh(mesh) = &output.shapes[0].shape else {
                panic!()
            };
            assert!(mesh.vertices.iter().all(|v| v.color.a() == 230));
        }
    }

    #[test]
    fn drones_and_words_dim_the_center_while_the_wings_keep_moving() {
        let mut stage = music("Techno", Mode::Procedural);
        let bounds = frame();
        let light = |stage: &Stage| {
            let club = Club::new(stage, bounds);
            let mut mesh = Mesh::default();
            club.paint(&mut mesh);
            let mut zones = [0u64; 2];
            for v in mesh.vertices {
                if v.pos.y > bounds.center().y {
                    continue;
                }
                let x = (v.pos.x - bounds.center().x).abs() / bounds.width();
                if x < 0.14 || x > 0.36 {
                    zones[usize::from(x > 0.36)] +=
                        u64::from(v.color.r()) + u64::from(v.color.g()) + u64::from(v.color.b());
                }
            }
            zones
        };
        let bright = light(&stage);
        stage.instrumental = 0.;
        let lyrics = light(&stage);
        assert!(lyrics[0] < bright[0] / 4 && lyrics[1] == bright[1]);
        stage.instrumental = 1.;
        stage.show.background.current = Background::Drones;
        let drones = light(&stage);
        assert!(drones[0] < bright[0] / 4 && drones[1] > 0);
        let crowd = |stage: &Stage| Club::new(stage, bounds).audience_image(1.);
        let still = crowd(&stage);
        assert!(still.pixels.iter().any(|c| c.a() != 0) && still == crowd(&stage));
        for _ in 0..15 {
            stage.show.groove.advance(1. / 30., 120., 0., [0.8; 2]);
        }
        assert!(still != crowd(&stage));
    }
}
