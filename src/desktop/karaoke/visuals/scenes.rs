use super::{Background, Rig, Theme, halo};
use eframe::egui::{Color32, Mesh, Pos2, Vec2, vec2};
use std::f32::consts::TAU;

fn polar(angle: f32) -> Vec2 {
    Vec2::angled(angle)
}

// Continuous luminous stroke with a thin core and a diffuse outer edge.
fn trace(mesh: &mut Mesh, n: usize, width: f32, color: Color32, point: impl Fn(f32) -> Pos2) {
    let mut p = point(0.);
    let mut tangent = Vec2::X;
    for k in 0..=n {
        let q = point(((k + 1).min(n)) as f32 / n as f32);
        if k < n {
            tangent = (q - p).normalized();
        }
        let normal = tangent.rot90() * width;
        let base = mesh.vertices.len() as u32;
        for (j, d) in [-3., -0.42, 0.42, 3.].into_iter().enumerate() {
            mesh.colored_vertex(
                p + normal * d,
                if j == 0 || j == 3 {
                    Color32::TRANSPARENT
                } else {
                    color
                },
            );
            if k > 0 && j > 0 {
                let v = base + j as u32;
                mesh.add_triangle(v - 5, v - 4, v);
                mesh.add_triangle(v - 5, v, v - 1);
            }
        }
        p = q;
    }
}

impl Rig<'_> {
    pub(super) fn scene(&self, mesh: &mut Mesh, scene: Background, gain: f32) {
        use Background::*;
        let t = self.show.motion;
        let beat = self.show.beats;
        let center = self.sky.center();
        let size = self.sky.size();
        let scale = size.y.min(size.x * 0.62);
        let width = (scale * 0.003).max(0.8);
        let colors = self.show.style.palette();
        let pulse = self.lights.pulse;
        let ink = |i: usize, alpha: f32| colors[i % 4].gamma_multiply((gain * alpha).min(1.));
        let white = Color32::WHITE.gamma_multiply(gain);
        let line = |mesh: &mut Mesh, a: Pos2, b: Pos2, color| {
            trace(mesh, 1, width, color, |u| a + (b - a) * u)
        };
        let light = |mesh: &mut Mesh, p: Pos2, r: f32, color: Color32| {
            halo(mesh, p, r * 3.2, color.gamma_multiply(0.29));
            halo(mesh, p, r, color);
        };
        match scene {
            Lanterns | Petals | Fireflies => {
                for i in 0..if scene == Lanterns { 24 } else { 90 } {
                    let seed = i as f32 * 2.399963;
                    let depth = 0.65 + 0.32 * seed.sin();
                    let u = (seed + t * depth * 0.067).fract();
                    let x = 0.44 * (seed * 3.7).sin() + 0.055 * (t * 0.61 + seed).sin();
                    let p = center + size * vec2(x, 0.5 - u);
                    let fade = (u * (1. - u) * 8.).min(1.);
                    match scene {
                        Lanterns => {
                            let r = depth * scale * 0.035;
                            let gold = Color32::from_rgb(255, 154, 54).gamma_multiply(gain * fade);
                            light(mesh, p, r * 1.8, gold);
                            trace(mesh, 32, width, gold, |v| {
                                let a = polar(v * TAU);
                                p + r * vec2(a.x, a.y * 1.36)
                            });
                            line(
                                mesh,
                                p + vec2(-r * 0.6, r),
                                p + vec2(r * 0.6, r),
                                white.gamma_multiply(fade),
                            );
                        }
                        Petals => {
                            let p = center + size * vec2(x, u - 0.5);
                            let axis = polar(t * depth + seed) * scale * depth * 0.033;
                            trace(mesh, 10, width * 1.6, ink(i, fade), |v| {
                                p + axis * (v - 0.5) + axis.rot90() * (v * TAU * 0.5).sin() * 0.32
                            });
                        }
                        _ => {
                            let p = center
                                + size * vec2(x, 0.31 * (seed * 1.77 + t * depth * 0.48).sin());
                            let glow = 0.6 + 0.4 * (t * 1.75 + seed).cos();
                            light(mesh, p, scale * 0.023 * depth, ink(i, glow));
                            halo(mesh, p, width * depth * 3.2, white.gamma_multiply(glow));
                        }
                    }
                }
            }
            Waves | Peaks => {
                for i in 0..12 {
                    let z = i as f32 / 12.;
                    trace(
                        mesh,
                        110,
                        width * (0.6 + z),
                        ink(i / 3, 0.30 + z * 0.49),
                        |u| {
                            let a = 10. * u + z * 4. + t * 0.57;
                            let h = if scene == Peaks {
                                -0.29
                                    * (a.sin() * 0.57
                                        + (a * 2.2).sin() * 0.33
                                        + (a * 5.7).sin() * 0.18)
                                        .abs()
                            } else {
                                0.11 * a.cos() + 0.055 * (a * 1.8 - t * 2.).sin()
                            };
                            center
                                + size * vec2(u - 0.5, z * 0.42 - 0.135 + h * (1. + 0.18 * pulse))
                        },
                    );
                }
            }
            Eclipse => {
                let radius = scale * 0.225;
                let drift = 0.65 * (0.24 * t).sin();
                for i in 0..128 {
                    let a = TAU * i as f32 / 128.;
                    let ray = polar(a);
                    let power = (0.55 + drift * ray.x).clamp(0.07, 1.);
                    let p = center + ray * radius;
                    halo(mesh, p, radius * 0.43, ink(0, power * 0.12));
                    line(
                        mesh,
                        p,
                        p + ray * radius * (0.13 + 0.08 * (a * 15. + t).sin() + 0.08 * pulse),
                        ink(1, power * 0.42),
                    );
                }
                trace(mesh, 128, width, white, |u| {
                    center + polar(u * TAU) * radius
                });
                light(
                    mesh,
                    center + polar(t * 0.23) * radius,
                    scale * 0.045,
                    white,
                );
            }
            Constellations => {
                let stars: [Pos2; 56] = std::array::from_fn(|i| {
                    let a = i as f32 * 2.399963;
                    center
                        + size
                            * vec2(
                                0.42 * (a + t * 0.05).cos(),
                                0.33 * (a * 3.63 + t * 0.12).sin(),
                            )
                });
                for (i, &p) in stars.iter().enumerate() {
                    for &q in &stars[..i] {
                        let fade = 1. - p.distance(q) / (scale * 0.21);
                        if fade > 0. {
                            line(mesh, p, q, ink(i, 0.58 * fade));
                        }
                    }
                    light(mesh, p, width * 3.3, ink(i, 1.));
                    halo(mesh, p, width * 1.8, white);
                }
            }
            Prism => {
                let vertex = |k: f32| {
                    center + scale * 0.29 * polar((k / 3. - 0.25) * TAU + 0.12 * (t * 0.37).sin())
                };
                for i in 0..3 {
                    line(mesh, vertex(i as f32), vertex(i as f32 + 1.), white);
                }
                let pivot = center + vec2(0., scale * 0.04 * (t * 0.91).cos());
                line(mesh, center - size * vec2(0.5, 0.19), pivot, white);
                light(mesh, pivot, scale * 0.05, white);
                for i in 0..16 {
                    let v = i as f32 / 15.;
                    let p = center + size * vec2(0.5, (v - 0.5) * (0.58 + 0.14 * pulse));
                    line(mesh, pivot, p, ink(i / 4, 0.75));
                }
            }
            Orbits | Rose | Vortex | Kaleidoscope => {
                let count = match scene {
                    Orbits => 5,
                    Rose => 8,
                    Vortex => 12,
                    _ => 16,
                };
                for i in 0..count {
                    let f = i as f32 / count as f32;
                    let angle = TAU * f + t * 0.18;
                    let axis = polar(angle);
                    let path = |u: f32| {
                        let a = TAU * u;
                        let xy = match scene {
                            Orbits => axis * a.cos() * 0.4 + axis.rot90() * a.sin() * 0.12,
                            Rose => {
                                polar(a + 0.18 * t + f * 0.42)
                                    * (0.26 + 0.12 * (7. * a + t).cos())
                                    * (0.46 + 0.57 * f)
                            }
                            Vortex => polar(angle + u * 4.6) * (0.04 + 0.51 * u * u),
                            _ => {
                                axis * (0.25 + 0.15 * a.cos())
                                    + axis.rot90() * a.sin() * (0.05 + 0.06 * (t + f * TAU).cos())
                            }
                        };
                        center + xy * scale * (1. + 0.035 * pulse)
                    };
                    trace(
                        mesh,
                        if scene == Rose { 196 } else { 72 },
                        width,
                        ink(i, 0.59),
                        path,
                    );
                    let u = (f + t * 0.18).fract();
                    light(
                        mesh,
                        path(u),
                        width * 4.,
                        ink(
                            i,
                            if scene == Vortex {
                                (u * (1. - u) * 5.).min(1.)
                            } else {
                                1.
                            },
                        ),
                    );
                }
            }
            Pendulums => {
                for i in 0..19 {
                    let f = i as f32 / 18.;
                    let pivot = center + size * vec2((f - 0.5) * 0.63, -0.5);
                    let a = 0.42 * ((1.1 + f * 0.48) * t + f * TAU).sin();
                    let p = pivot + polar(a + TAU * 0.25) * scale * (0.66 - 0.19 * f);
                    line(mesh, pivot, p, ink(i, 0.34));
                    light(mesh, p, scale * 0.026, ink(i, 1.));
                    halo(mesh, p, scale * 0.009, white);
                }
            }
            Fountain => {
                for i in 0..15 {
                    let f = i as f32 / 14. - 0.5;
                    let height = 0.46 + 0.22 * (t * 1.35 + f * 6.).cos() + 0.055 * pulse;
                    let path =
                        |u: f32| center + size * vec2(f * u, 0.42 - 4. * height * u * (1. - u));
                    trace(mesh, 44, width, ink(i, 0.46), path);
                    for k in 0..14 {
                        let u = ((k as f32 + f) / 14. + 0.5 + t * 0.52).fract();
                        light(mesh, path(u), width * 2.7, ink(i, 0.91));
                    }
                }
            }
            Warp | Comets => {
                let warp = scene == Warp;
                for i in 0..if warp { 154 } else { 19 } {
                    let seed = i as f32 * 2.399963;
                    let u = (seed * 1.39 + t * (0.26 + 0.09 * seed.cos())).fract();
                    let fade = (u * (1. - u) * 6.).min(1.);
                    let path = |v: f32| {
                        let h = u * (1. - (1. - v) * if warp { 0.24 } else { 0.37 });
                        let xy = if warp {
                            polar(seed + t * 0.11) * (0.026 + 0.76 * h * h)
                        } else {
                            vec2(
                                0.55 - 1.10 * h,
                                0.26 * seed.sin()
                                    + 0.42 * (h - 0.5)
                                    + 0.085 * (h * 4. + seed).cos(),
                            )
                        };
                        center + size * xy
                    };
                    trace(mesh, 8, width, ink(i, fade * 0.53), path);
                    light(
                        mesh,
                        path(1.),
                        width * if warp { 2. } else { 5. },
                        ink(i, fade),
                    );
                }
            }
            Lightning => {
                for i in 0..5 {
                    let u = beat * 0.42 + i as f32 * 0.21;
                    let phase = u.fract();
                    let alpha = (phase * TAU * 0.5).sin().powi(3);
                    let seed = u.floor() * 17. + i as f32 * 3.7;
                    let bolt = |v: f32| {
                        center
                            + size
                                * vec2(
                                    0.32 * seed.sin()
                                        + 0.08 * (v * 5. + seed).sin()
                                        + 0.036 * (v * 13. + seed * 2.).sin()
                                        + 0.017 * (v * 41. + seed).sin()
                                        + 0.012 * (v * v * 239. + seed).cos(),
                                    v - 0.5,
                                )
                    };
                    trace(mesh, 48, width * 1.9, ink(i, alpha), bolt);
                    trace(mesh, 48, width * 0.53, white.gamma_multiply(alpha), bolt);
                    for k in 1..4 {
                        let p = bolt(k as f32 * 0.25);
                        trace(mesh, 15, width * 0.6, ink(i, alpha * 0.65), |v| {
                            p + scale
                                * vec2(
                                    v * 0.18 * (seed + k as f32).sin(),
                                    v * (0.16 + 0.02 * (v * 41.).sin()),
                                )
                        });
                    }
                }
            }
            City => {
                let rap = self.show.style.selection.main == Some(Theme::Rap);
                // The illustrated city already has meters on its own facades.
                if rap && self.show.style.image().is_some() {
                    return;
                }
                // Keep one facade per column so the levels remain readable.
                let columns = if rap { self.lights.spectrum.len() } else { 26 };
                for row in 0..if rap { 1 } else { 2 } {
                    for i in 0..columns {
                        let seed = (i + row * 26) as f32 * 2.399963;
                        let h =
                            0.11 + (0.19 + 0.16 * seed.sin()) * (if row == 0 { 1.8 } else { 0.95 });
                        let x = if rap {
                            (i as f32 + 0.5) / columns as f32
                        } else {
                            i as f32 / 25.
                        };
                        let base = center + size * vec2(x - 0.5, 0.47);
                        let roof = base - vec2(0., size.y * h);
                        let edge = vec2(size.x * 0.018, 0.);
                        let tint = ink(i, 0.64);
                        line(mesh, roof - edge, roof + edge, tint);
                        for sign in [-1., 1.] {
                            line(mesh, roof + edge * sign, base + edge * sign, tint);
                        }
                        let floors = (h * 29.) as usize - 1;
                        let on = if rap {
                            (self.lights.spectrum[i] * floors as f32).round() as usize
                        } else {
                            floors
                        };
                        for k in (floors - on + 1)..=floors {
                            for col in -1..=1 {
                                let p = roof
                                    + vec2(edge.x * col as f32 * 0.57, k as f32 * size.y / 29.);
                                let glow = if rap {
                                    1.
                                } else {
                                    (seed + col as f32 * 6.8 + 3.1 * k as f32 + beat * 0.85).cos()
                                };
                                if glow > 0. {
                                    halo(mesh, p, width * 2.6, ink(i + k, glow));
                                }
                            }
                        }
                    }
                }
            }
            _ => unreachable!("original scenes are rendered by paint_stage"),
        }
    }
}
