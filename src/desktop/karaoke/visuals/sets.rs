// Permanent scenic elements under the rotating light programmes.
use super::{Rig, Theme, halo, line};
use eframe::egui::{Color32, Mesh, Rect, vec2};
use std::f32::consts::TAU;

impl Rig<'_> {
    pub(super) fn set(&self, mesh: &mut Mesh, gain: f32) {
        use Theme::*;
        let beat = self.show.beats;
        let kick = self.lights.pulse;
        let sky = self.sky;
        let height = sky.height();
        let colors = self.show.style.palette();
        match self.show.style.selection.main {
            Some(Synthwave) if self.sign < 0. => {
                let r = (height * 0.36).min(self.axes.x * 0.6);
                let center = sky.center_bottom() - vec2(0., r * 0.89);
                halo(
                    mesh,
                    center,
                    r * 1.65,
                    colors[0].gamma_multiply(gain * 0.58),
                );
                // Horizontal slits widen toward the vanishing line.
                for i in 0..96 {
                    let t = (i as f32 + 0.5) / 96.;
                    if t > 0.42 && i % 8 < ((t - 0.42) * 9.) as usize + 1 {
                        continue;
                    }
                    let y = 2. * t - 1.;
                    let x = (1. - y * y).sqrt() * r;
                    let p = center + vec2(0., y * r);
                    let color = Color32::from_rgb(255, 195, 70).lerp_to_gamma(colors[0], t);
                    line(
                        mesh,
                        p - vec2(x, 0.),
                        p + vec2(x, 0.),
                        r / 95.,
                        color.gamma_multiply(gain),
                    );
                }
            }
            Some(Pop | Techno | Electro) => {
                let techno = self.show.style.selection.main == Some(Techno);
                let cols = if techno { 5 } else { 12 };
                let cell = vec2(self.axes.x * 0.35 / cols as f32, height * 0.88 / 24.);
                for x in 0..cols {
                    let u = x as f32 / cols as f32;
                    let phase = beat * TAU / 4. + u * 4.;
                    for y in 0..24 {
                        let v = y as f32 / 24.;
                        let wave = if techno {
                            (1. - (v - 0.45 - 0.36 * phase.sin()).abs() * 9.).max(0.)
                        } else {
                            (0.5 + 0.5 * (phase + v * 9.).cos()).powi(4)
                        };
                        let p = sky.center_bottom()
                            + vec2(
                                self.sign * self.axes.x * (0.56 + u * 0.35),
                                -height * (0.04 + v * 0.88),
                            );
                        let tint = colors[0].lerp_to_gamma(colors[1], u);
                        let value = 0.07 + wave * (0.46 + kick * 0.4);
                        let size = if techno {
                            cell * vec2(0.13, 0.98)
                        } else {
                            cell * 0.64
                        };
                        mesh.add_colored_rect(
                            Rect::from_center_size(p, size),
                            tint.gamma_multiply(gain * value),
                        );
                    }
                }
            }
            Some(Ambient) => self.aurora(mesh, gain * 0.72),
            Some(Metal) => {
                for i in 0..72 {
                    let seed = i as f32 * 2.39996;
                    let t = (self.show.motion * 0.26 + seed).fract();
                    let p = self.ground(0.79 + 0.14 * (seed * 5. + t).sin(), 0.05)
                        - vec2(0., height * t * (0.55 + 0.25 * seed.sin()));
                    let strength = (1. - t) * gain * (0.48 + 0.52 * kick);
                    halo(
                        mesh,
                        p,
                        2. + 4. * kick,
                        Color32::from_rgb(255, 119, 32).gamma_multiply(strength),
                    );
                }
            }
            Some(Funk) => {
                for i in 0..7 {
                    let phase = beat * TAU / 8. + i as f32 * 0.4;
                    let mut last = sky.center_bottom();
                    for j in 0..=60 {
                        let t = j as f32 / 60.;
                        let p = sky.center_bottom()
                            + vec2(
                                self.sign
                                    * self.axes.x
                                    * (0.6 + 0.22 * (t * 7. + phase).sin() + 0.035 * i as f32),
                                -height * t,
                            );
                        if j > 0 {
                            line(
                                mesh,
                                last,
                                p,
                                height * 0.012,
                                colors[i % 4].gamma_multiply(gain * 0.43),
                            );
                        }
                        last = p;
                    }
                }
            }
            _ => {}
        }
    }
}
