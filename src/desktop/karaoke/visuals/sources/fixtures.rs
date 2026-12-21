use super::{Scene, Theme, halo, stereo_gain};
use eframe::egui::{Color32, Mesh, Pos2, Vec2, vec2};
use std::f32::consts::TAU;

// Pairs of lens centers measured independently on the left and right of the
// UHD artwork. The painted rig is slightly asymmetric, even within a bank.
type Pair = ((u16, u16), (u16, u16));
struct Bank {
    lenses: &'static [Pair],
    // Projected optical axis and throw in artwork pixels, for the left side.
    axis: (f32, f32),
    radius: f32,
    moving: bool,
}

const fn fixed(lenses: &'static [Pair], axis: (f32, f32), radius: f32) -> Bank {
    Bank {
        lenses,
        axis,
        radius,
        moving: false,
    }
}

const ROCK: &[Bank] = &[
    // The top panels face downstage. Their two rows remain parallel.
    fixed(
        &[
            ((537, 126), (3315, 126)),
            ((570, 147), (3282, 147)),
            ((603, 167), (3249, 168)),
            ((632, 187), (3219, 187)),
            ((515, 181), (3337, 181)),
            ((548, 200), (3304, 200)),
            ((581, 220), (3270, 219)),
            ((612, 237), (3240, 238)),
        ],
        (780., 1680.),
        15.,
    ),
    fixed(
        &[
            ((749, 263), (3100, 264)),
            ((773, 280), (3076, 280)),
            ((797, 295), (3052, 295)),
            ((820, 310), (3029, 310)),
            ((730, 309), (3120, 310)),
            ((755, 324), (3095, 325)),
            ((779, 339), (3070, 339)),
            ((803, 353), (3048, 352)),
        ],
        (1100., 1530.),
        12.,
    ),
    // Cross-light from the vertical trusses and the cases at stage level.
    fixed(
        &[
            ((500, 792), (3352, 792)),
            ((532, 801), (3320, 802)),
            ((496, 853), (3356, 852)),
            ((527, 860), (3325, 861)),
        ],
        (1670., 710.),
        12.,
    ),
    fixed(
        &[
            ((491, 1100), (3361, 1099)),
            ((523, 1105), (3329, 1106)),
            ((487, 1161), (3365, 1161)),
            ((519, 1166), (3334, 1167)),
        ],
        (1450., 365.),
        12.,
    ),
    fixed(
        &[
            ((363, 1554), (3487, 1554)),
            ((407, 1556), (3442, 1556)),
            ((360, 1587), (3489, 1587)),
            ((405, 1587), (3444, 1587)),
        ],
        (1050., -470.),
        13.,
    ),
    fixed(
        &[((497, 1710), (3358, 1710)), ((721, 1693), (3127, 1692))],
        (1350., -245.),
        15.,
    ),
    // Side spill is cut off by the hanging speaker cabinets.
    fixed(&[((32, 936), (3810, 936))], (54., 27.), 10.),
    // Blue heads in the mist and the two larger swivelling heads on cases.
    Bank {
        lenses: &[((470, 1349), (3377, 1350))],
        axis: (1040., -490.),
        radius: 8.,
        moving: true,
    },
    Bank {
        lenses: &[((527, 1422), (3320, 1416))],
        axis: (900., -1010.),
        radius: 9.,
        moving: true,
    },
    Bank {
        lenses: &[((608, 1434), (3240, 1434))],
        axis: (530., -1140.),
        radius: 8.,
        moving: true,
    },
    Bank {
        lenses: &[((235, 1484), (3615, 1484))],
        axis: (1150., -810.),
        radius: 14.,
        moving: true,
    },
];

const METAL: &[Bank] = &[fixed(
    &[((675, 1564), (3176, 1564)), ((791, 1569), (3060, 1568))],
    (1650., -935.),
    14.,
)];

impl Bank {
    fn direction(&self, index: usize, beat: f32, sign: f32) -> Vec2 {
        let mut axis = vec2(self.axis.0, self.axis.1);
        if self.moving {
            // Fixed mounts don't pan. Keep the yokes within 11° of their painted pose.
            let swing = 0.19 * (beat * TAU / 12. + self.axis.0 * 0.004).sin();
            axis = axis * swing.cos() + axis.rot90() * swing.sin();
        }
        // Adjacent columns are aimed a few degrees apart. Account for the
        // projected offset of the two lenses along the same line of sight.
        if self.lenses.len() == 4 {
            let tilt = if index % 2 == 0 { 0.037 } else { -0.037 };
            axis += axis.rot90() * (tilt * axis.y.signum());
        }
        axis.x *= sign;
        axis
    }
}

// A beam starts at the aperture's full width, with a bright core. Scattering
// widens the penumbra while the shaft loses energy with distance in the haze.
fn shaft(mesh: &mut Mesh, origin: Pos2, axis: Vec2, aperture: f32, spread: f32, color: Color32) {
    let normal = axis.normalized().rot90();
    for (row, (t, falloff)) in [
        (0., 1.),
        (0.035, 0.87),
        (0.14, 0.59),
        (0.34, 0.37),
        (0.62, 0.20),
        (0.84, 0.08),
        (1., 0.),
    ]
    .into_iter()
    .enumerate()
    {
        let center = origin + axis * t;
        let width = aperture + t * spread;
        for (col, (offset, gain)) in [
            (-1., 0.),
            (-0.54, 0.22),
            (-0.25, 0.71),
            (0., 1.),
            (0.25, 0.71),
            (0.54, 0.22),
            (1., 0.),
        ]
        .into_iter()
        .enumerate()
        {
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(
                center + normal * (offset * width),
                color.gamma_multiply(falloff * gain),
            );
            if row > 0 && col > 0 {
                mesh.add_triangle(i - 8, i - 7, i);
                mesh.add_triangle(i - 8, i, i - 1);
            }
        }
    }
}

impl Scene<'_> {
    pub(super) fn fixtures(&mut self) {
        let rock = self.theme == Theme::Rock;
        let banks = match self.theme {
            Theme::Rock => ROCK,
            Theme::Metal => METAL,
            _ => return,
        };
        let size = vec2(3840., 2160.);
        let scale = self.rect.size() / size;
        let beat = self.stage.show.beats;
        let audio = self.stage.lights;
        let gentle = self.stage.show.style.settings.gentle;
        for (group, bank) in banks.iter().enumerate() {
            for (index, &(left, right)) in bank.lenses.iter().enumerate() {
                // Run the chase through individual lamps, never through the aim.
                let phase = beat * TAU / 4. - group as f32 * 1.17 - index as f32 * 0.82;

                for (side, (x, y)) in [left, right].into_iter().enumerate() {
                    let sign = if side == 0 { 1. } else { -1. };
                    let stereo = stereo_gain(-sign, self.stage.levels);
                    // Alternate the kick and treble accents between adjacent
                    // lenses. Opposite wings answer two beats apart.
                    let chase = (0.5 + 0.5 * sign * phase.cos()).powi(4);
                    let treble = (index + group + side) % 2 == 1;
                    let accent = if treble { audio.sparkle } else { audio.pulse };
                    let center = vec2(x as f32, y as f32);
                    let origin = self.rect.min + self.rect.size() * (center / size);
                    let axis =
                        bank.direction(index, beat + side as f32 * 3. + group as f32 * 0.71, sign)
                            * scale;
                    let level = self.stage.levels[side];
                    let power = (0.06
                        + 0.12 * level
                        + chase * (0.1 + 0.42 * level)
                        + 0.08 * audio.sparkle
                        + 0.25 * audio.pulse
                        + 0.33 * accent)
                        .min(1.)
                        * if gentle { 0.4 } else { 1. };
                    let color = if bank.moving {
                        Color32::from_rgb_additive(78, 187, 255)
                    } else if self.theme == Theme::Metal {
                        Color32::from_rgb_additive(255, 120, 42)
                    } else {
                        Color32::from_rgb_additive(255, 175, 79)
                    };
                    let power = if rock && !gentle {
                        // Raise the sustained output but keep extra headroom for the kick.
                        0.12 + power * 0.94 + 0.22 * level + 0.18 * audio.pulse
                    } else if !rock && !gentle {
                        0.36 + 0.92 * power + 0.26 * level
                    } else {
                        power
                    };
                    let power = power * stereo;
                    let color = if rock {
                        let wash = super::super::rock_color(beat, side).additive();
                        color
                            .lerp_to_gamma(wash, if bank.moving { 0.25 } else { 0.66 })
                            .lerp_to_gamma(Color32::WHITE.additive(), 0.20 * audio.pulse)
                    } else {
                        color
                    };
                    let radius = bank.radius * scale.x.min(scale.y);
                    self.expose(
                        center / 8.,
                        vec2(1.35, 1.7) * (bank.radius / 8.),
                        (power - 0.44) * 1.24,
                    );
                    halo(
                        &mut self.glow,
                        origin,
                        radius * 3.4,
                        color.gamma_multiply(0.53 * power),
                    );
                    halo(
                        &mut self.glow,
                        origin,
                        radius * 1.3,
                        Color32::WHITE.additive().gamma_multiply(0.75 * power),
                    );
                    let spread = if !rock && !gentle {
                        0.062
                    } else if bank.moving {
                        0.026
                    } else if bank.lenses.len() > 4 {
                        0.025
                    } else {
                        0.036
                    };
                    let spread = spread
                        * if gentle {
                            1.
                        } else if treble {
                            0.92 - 0.31 * accent
                        } else {
                            1. + 0.66 * accent
                        };
                    let strength = if !rock && !gentle {
                        1.12
                    } else if bank.moving {
                        0.87
                    } else if bank.lenses.len() > 4 {
                        0.46
                    } else {
                        0.58
                    };
                    if rock || !gentle {
                        // A wider skirt of scattered light makes the air between
                        // the narrow individual shafts visible in the haze.
                        shaft(
                            &mut self.glow,
                            origin,
                            axis * 1.12,
                            radius * 1.9,
                            axis.length() * spread * 3.2,
                            color.gamma_multiply(power * strength * 0.24),
                        );
                        if rock && group < 2 {
                            let pool = origin + axis;
                            let start = self.glow.vertices.len();
                            halo(
                                &mut self.glow,
                                pool,
                                scale.x * 250.,
                                color.gamma_multiply(0.13 * power),
                            );
                            for v in &mut self.glow.vertices[start..] {
                                v.pos.y = pool.y + (v.pos.y - pool.y) * 0.13;
                            }
                        }
                    }
                    if treble && !gentle {
                        shaft(
                            &mut self.glow,
                            origin,
                            axis * 1.18,
                            radius * 0.5,
                            axis.length() * 0.008,
                            color
                                .lerp_to_gamma(Color32::WHITE.additive(), 0.53)
                                .gamma_multiply(power * accent * (0.28 + 0.47 * chase)),
                        );
                    }
                    let strength = if rock { strength * 1.28 } else { strength };
                    shaft(
                        &mut self.glow,
                        origin,
                        axis * if rock && group >= 2 { 1.16 } else { 1. },
                        radius * 1.12,
                        axis.length() * spread,
                        color.gamma_multiply(power * strength),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Stage;
    use super::*;
    use eframe::egui::{Rect, TextureId, pos2};
    #[test]
    fn individual_lenses_emit_from_their_centers_at_every_scale() {
        let mut stage = Stage {
            levels: [0.9; 2],
            instrumental: 1.,
            ..Default::default()
        };
        stage.lights.pulse = 1.;
        for size in [vec2(800., 600.), vec2(3840., 2160.), vec2(2200., 900.)] {
            let rect = Rect::from_min_size(pos2(32., 47.), size);
            let mut photo = Mesh::with_texture(TextureId::Managed(1));
            let mut scene = Scene {
                rect,
                theme: Theme::Rock,
                stage: &stage,
                photo: &mut photo,
                glow: Mesh::default(),
            };
            scene.fixtures();
            assert!(scene.glow.is_valid());
            let mut centers = std::collections::HashSet::new();
            for bank in ROCK {
                for &(left, right) in bank.lenses {
                    for (x, y) in [left, right] {
                        assert!(centers.insert((x, y)));
                        let p = rect.min + vec2(x as f32 / 3840., y as f32 / 2160.) * size;
                        // The first cross-section of each shaft straddles the aperture.
                        assert!(scene.glow.vertices.windows(7).any(|v| v[3].pos.distance(p)
                            < 0.01
                            && v[3].color.r() > 0
                            && ((v[0].pos - p) + (v[6].pos - p)).length() < 0.01
                            && v[0].pos.distance(v[6].pos) > 0.1));
                    }
                }
            }
            assert_eq!(centers.len(), 70);
        }
    }
    #[test]
    fn only_yokes_sweep_and_fixed_banks_point_inward() {
        for bank in ROCK.iter().chain(METAL) {
            for i in 0..bank.lenses.len() {
                let initial = bank.direction(i, 0., 1.);
                for tick in 1..=48 {
                    let beat = tick as f32 / 4.;
                    let left = bank.direction(i, beat, 1.);
                    let right = bank.direction(i, beat, -1.);
                    assert!(left.x > 0. && right.x < 0.);
                    if bank.moving {
                        assert!(left.y < 0.);
                        let axis = vec2(bank.axis.0, bank.axis.1);
                        assert!(axis.normalized().dot(left.normalized()) > 0.98);
                    } else {
                        assert_eq!(left, initial);
                    }
                }
            }
        }
    }
}
