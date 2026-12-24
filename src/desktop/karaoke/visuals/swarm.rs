use super::{LIGHT_PATTERN_BEATS, Lights, Rig, halo, stereo_level};
use eframe::egui::{self, Color32, Mesh, Vec2};
use std::f32::consts::TAU;
use std::sync::OnceLock;

const COUNT: usize = 160;
pub(super) const PROGRAMS: usize = 8;
mod figures;
const FIGURES: usize = 7;
const FIGURE_SECONDS: f32 = 30.0;
const TRANSIT: f32 = 15.0;
pub(super) const SHOW_SECONDS: f32 = FIGURES as f32 * FIGURE_SECONDS;

// Each half of the formation follows a continuous path from top to bottom.
fn formation(index: usize, t: f32) -> (Vec2, Color32) {
    use std::f32::consts::PI;
    let a = t * PI;
    let (x, y) = a.sin_cos();
    let radial = egui::vec2(x, -y);
    match index % 5 {
        0 => {
            // Heart
            let h = 13.0 * y - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
            (
                egui::vec2(0.46 * x.powi(3), -(h + 2.5) * 0.028),
                Color32::from_rgb(255, 66, 133),
            )
        }
        1 => {
            // Five-pointed star
            let corner = |k: usize| {
                let (s, c) = (k as f32 * PI / 5.0).sin_cos();
                egui::vec2(s, -c) * if k % 2 == 0 { 0.47 } else { 0.21 }
            };
            let edge = (t * 5.0) as usize;
            (
                egui::lerp(corner(edge)..=corner(edge + 1), (t * 5.0).fract()),
                Color32::from_rgb(255, 183, 45),
            )
        }
        2 => (
            egui::vec2(0.79 * x, -0.27 * (2.0 * a).sin()),
            Color32::from_rgb(47, 237, 251),
        ), // Infinity
        3 => {
            // Butterfly wings
            let r = 0.33 - 0.17 * (4.0 * a).cos() + 0.065 * y;
            (
                egui::vec2(1.6 * x, -y) * r,
                Color32::from_rgb(197, 102, 255),
            )
        }
        _ => (
            radial * (0.33 + 0.12 * (6.0 * a).cos()),
            Color32::from_rgb(62, 255, 177),
        ), // Flower
    }
}

#[derive(Clone, Copy)]
struct Point {
    xy: Vec2,
    z: f32,
}

struct View {
    yaw: (f32, f32),
    pitch: (f32, f32),
}

impl View {
    fn at(time: f32) -> Self {
        // Cross the front halfway through each hold. Reverse gently during
        // the next flight, without resetting the camera between figures.
        let middle = (TRANSIT + FIGURE_SECONDS) * 0.5;
        let phase = (time - middle) * TAU / (2.0 * FIGURE_SECONDS);
        let yaw = 0.76 * phase.sin() + 0.065 * (3.0 * phase).sin();
        let pitch = 0.25 * (2.0 * phase + 0.45).sin();
        Self {
            yaw: yaw.sin_cos(),
            pitch: pitch.sin_cos(),
        }
    }

    fn project(&self, point: Point) -> (Vec2, f32) {
        let (sy, cy) = self.yaw;
        let (sp, cp) = self.pitch;
        let x = cy * point.xy.x + sy * point.z;
        let z = cy * point.z - sy * point.xy.x;
        let y = cp * point.xy.y - sp * z;
        let z = cp * z + sp * point.xy.y;
        let scale = 2.45 / (2.45 + z);
        (egui::vec2(x, y) * scale, scale)
    }
}

fn target(step: usize, i: usize) -> (Point, Color32) {
    let a = TAU * i as f32 / COUNT as f32;
    let c = a.cos();
    let rgb = Color32::from_rgb;
    match step % FIGURES {
        1 => {
            // Fibonacci sphere
            let y = (i as f32 + 0.5) * 2.0 / COUNT as f32 - 1.0;
            let r = (1.0 - y * y).sqrt() * 0.49;
            let (x, z) = (i as f32 * 2.3999631).sin_cos();
            (
                Point {
                    xy: egui::vec2(x * r, y * 0.49),
                    z: z * r,
                },
                rgb(66, 196, 255).lerp_to_gamma(rgb(214, 110, 255), 0.5 + 0.5 * y),
            )
        }
        4 => {
            // Two intertwined helices
            let (x, z) = (4.0 * a + (i % 2) as f32 * TAU * 0.5).sin_cos();
            (
                Point {
                    xy: egui::vec2(1.48 * (a / TAU - 0.5), x * 0.29),
                    z: z * 0.34,
                },
                if i % 2 == 0 {
                    rgb(255, 154, 42)
                } else {
                    rgb(95, 244, 227)
                },
            )
        }
        _ => {
            let shape = [0, 0, 1, 2, 0, 3, 4][step % FIGURES];
            let t = (i % 80) as f32 / 80.0;
            let (mut xy, color) = formation(shape, if i < 80 { t } else { 1.0 - t });
            if i >= 80 {
                xy.x = -xy.x;
            }
            // Give the contours a tubular cross-section and bend them in depth.
            let (ring, depth) = (a * 37.0).sin_cos();
            xy *= 1.0 + ring * 0.044;
            let z = match shape {
                2 => 0.33 * c,
                3 => -0.55 * xy.x.abs() + 0.13,
                _ => 0.065 * (a * 3.0).cos(),
            } + depth * 0.055;
            (Point { xy, z }, color)
        }
    }
}

fn alternate_target(step: usize, i: usize) -> (Point, Color32) {
    let a = TAU * i as f32 / COUNT as f32;
    let (s, c) = a.sin_cos();
    let rgb = Color32::from_rgb;
    let gold = rgb(255, 182, 68);
    let blue = rgb(76, 208, 255);
    let pink = rgb(255, 86, 174);
    let mint = rgb(67, 255, 194);
    let (x, y, z, color) = match step {
        // Saturn with a tilted ring.
        0 if i < 96 => {
            let v = (i as f32 + 0.5) / 48. - 1.;
            let r = 0.30 * (1. - v * v).sqrt();
            let (x, z) = (i as f32 * 2.399963).sin_cos();
            (
                r * x,
                0.30 * v,
                r * z,
                gold.lerp_to_gamma(pink, 0.5 + 0.5 * v),
            )
        }
        0 => {
            let (z, x) = (TAU * i as f32 / 64.).sin_cos();
            (0.66 * x, 0.13 * z - 0.19 * x, 0.55 * z, blue)
        }
        // Trefoil knot.
        1 => (
            0.20 * (s + 2. * (2. * a).sin()),
            0.16 * (c - 2. * (2. * a).cos()),
            -0.28 * (3. * a).sin(),
            mint,
        ),
        // Four edges per axis, with the corners included on the x axis.
        2 => {
            let axis = if i < 56 {
                0
            } else if i < 108 {
                1
            } else {
                2
            };
            let edge = i % 4;
            let sign = |bit| if edge & bit == 0 { -0.30 } else { 0.30 };
            let t = if axis == 0 {
                (i / 4) as f32 / 13.
            } else {
                (((i - 56) / 4) % 13 + 1) as f32 / 14.
            };
            let mut xyz = [t * 0.6 - 0.3, sign(1), sign(2)];
            xyz.rotate_right(axis);
            let [x, y, z] = xyz;
            let (s, c) = 0.48_f32.sin_cos();
            let depth = c * z - s * x;
            (
                c * x + s * z,
                0.96 * y - 0.28 * depth,
                0.28 * y + 0.96 * depth,
                blue.lerp_to_gamma(pink, xyz[1] + 0.5),
            )
        }
        // Jellyfish dome and eight trailing tentacles.
        3 if i < 80 => {
            let h = i as f32 / 80.;
            let r = 0.39 * (1. - h * h).sqrt();
            let (x, z) = (i as f32 * 2.399963).sin_cos();
            (r * x, -0.05 - 0.35 * h, r * z, pink.lerp_to_gamma(blue, h))
        }
        3 => {
            let u = (i % 10) as f32 / 9.;
            let (x, z) = (TAU * (i / 10) as f32 / 8.).sin_cos();
            (
                0.28 * x + 0.06 * (u * 7. + z).sin(),
                0.45 * u,
                0.28 * z,
                blue.lerp_to_gamma(mint, u),
            )
        }
        // Crown with eight spires and a double band.
        4 => {
            let (z, x) = (2. * a).sin_cos();
            let h = if i < 80 {
                0.5 + 0.5 * (16. * a).cos()
            } else {
                0.
            };
            let r = 0.39 + 0.14 * h;
            (
                x * r,
                if i < 80 {
                    0.02 - 0.41 * h
                } else {
                    0.21 - 0.07 * (i % 2) as f32
                },
                z * r,
                gold,
            )
        }
        // Five curling arms.
        5 => {
            let t = (i % 32) as f32 / 32.;
            let (y, x) = (TAU * (i / 32) as f32 / 5. + 3.6 * t).sin_cos();
            (
                0.55 * t * x,
                0.47 * t * y,
                0.22 * (t * TAU).cos(),
                pink.lerp_to_gamma(gold, t),
            )
        }
        // Toroidal lantern.
        _ => {
            let (v, u) = (a * 20.).sin_cos();
            let r = 0.39 + 0.105 * u;
            (
                r * c,
                0.063 * v + 0.8 * r * s,
                0.6 * r * s - 0.084 * v,
                mint.lerp_to_gamma(blue, 0.5 + 0.5 * v),
            )
        }
    };
    (
        Point {
            xy: egui::vec2(x, y),
            z,
        },
        color,
    )
}

// Keep the drawing order attached to the destination through all path swaps.
type Formation = [(Point, Color32, usize); COUNT];

fn launch(i: usize) -> Point {
    Point {
        xy: egui::vec2(((i % 16) as f32 - 7.5) * 0.075, 0.64),
        z: ((i / 16) as f32 - 4.5) * 0.085,
    }
}

// Assign destinations once. Swapping two destinations reduces their combined
// squared travel when their displacement vectors point in opposite directions.
fn choreography(program: usize) -> &'static [Formation; FIGURES] {
    static PATHS: [OnceLock<[Formation; FIGURES]>; PROGRAMS] =
        [const { OnceLock::new() }; PROGRAMS];
    PATHS[program].get_or_init(|| {
        let mut start = std::array::from_fn::<_, COUNT, _>(launch);
        std::array::from_fn(|step| {
            let mut end = std::array::from_fn::<_, COUNT, _>(|i| {
                let (point, color) = match program {
                    0 => target(step, i),
                    1 => alternate_target(step, i),
                    _ => figures::target((program - 2) * FIGURES + step, i),
                };
                (point, color, i)
            });
            for _ in 0..12 {
                let mut changed = false;
                for i in 0..COUNT {
                    for j in i + 1..COUNT {
                        let a = start[i];
                        let b = start[j];
                        let (p, q) = (end[i].0, end[j].0);
                        if (a.xy - b.xy).dot(p.xy - q.xy) + (a.z - b.z) * (p.z - q.z) < -1e-6 {
                            end.swap(i, j);
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            start = end.map(|(point, _, _)| point);
            end
        })
    })
}

// Integrate a smooth velocity ramp, cruising at constant speed between ramps.
fn progress(t: f32) -> f32 {
    const RAMP: f32 = 0.25;
    let ramp = |u: f32| RAMP * u.powi(3) * (1.0 - 0.5 * u) / (1.0 - RAMP);
    if t < RAMP {
        ramp(t / RAMP)
    } else if t > 1.0 - RAMP {
        1.0 - ramp((1.0 - t) / RAMP)
    } else {
        (t - 0.5 * RAMP) / (1.0 - RAMP)
    }
}

fn drone(time: f32, i: usize, program: usize) -> (Point, Color32, usize) {
    let paths = choreography(program);
    let elapsed = time.max(0.0);
    let step = ((elapsed / FIGURE_SECONDS) as usize).min(FIGURES - 1);
    let (from, color, _) = if step == 0 {
        (launch(i), Color32::from_rgb(89, 180, 255), i)
    } else {
        paths[step - 1][i]
    };
    let (to, next, rank) = paths[step][i];
    let delay = 0.8 * (from.xy.x + 0.8);
    let u = ((elapsed - step as f32 * FIGURE_SECONDS - delay) / TRANSIT).clamp(0.0, 1.0);
    let ease = progress(u);
    let lift = 4.0 * ease * (1.0 - ease);
    let pos = Point {
        xy: egui::lerp(from.xy..=to.xy, ease) - egui::vec2(0.0, 0.07 * lift),
        z: egui::lerp(from.z..=to.z, ease),
    };
    (pos, color.lerp_to_gamma(next, ease), rank)
}

// A narrow leading edge followed by a longer, gently fading wake.
fn crest(phase: f32) -> f32 {
    let d = (phase + 0.5).rem_euclid(1.) - 0.5;
    let width = if d < 0. { 0.064 } else { 0.26 };
    (1. - (d / width).abs()).max(0.).powi(2)
}

fn spectrum(turn: f32) -> Color32 {
    let rgb = Color32::from_rgb;
    let stops = [
        rgb(18, 226, 255),
        rgb(76, 84, 255),
        rgb(226, 49, 255),
        rgb(255, 45, 91),
        rgb(255, 174, 27),
        rgb(255, 244, 117),
        rgb(29, 255, 151),
    ];
    let u = turn.rem_euclid(1.) * stops.len() as f32;
    let i = u as usize;
    stops[i % stops.len()].lerp_to_gamma(stops[(i + 1) % stops.len()], u.fract())
}

struct Led {
    color: Color32,
    peak: f32,
    brightness: f32,
}

fn illuminate(
    xy: Vec2,
    base: Color32,
    rank: usize,
    show: &super::Show,
    audio: Lights,
    level: f32,
) -> Led {
    let beat = show.beats;
    let bar = beat / 4.;
    // Keep the wave speed and blend directions over the last two beats.
    let sweep = |pattern: usize| {
        let phase = match pattern % 5 {
            0 => xy.x * 1.35 + xy.y * 0.48,
            1 => xy.length() * 2.2,
            2 => -xy.y * 1.62 + xy.x * 0.34,
            3 => xy.y.atan2(xy.x) * 2. / TAU + xy.length() * 0.72,
            _ => -xy.x.abs() * 2.1,
        };
        crest(bar - phase) + 0.46 * crest(bar - phase + 0.5)
    };
    let pattern = (beat / LIGHT_PATTERN_BEATS) as usize + show.program;
    let remaining = LIGHT_PATTERN_BEATS - beat % LIGHT_PATTERN_BEATS;
    let blend = progress((1. - remaining / 2.).clamp(0., 1.));
    let wave = egui::lerp(sweep(pattern)..=sweep(pattern + 1), blend);

    // During flight the path assignment scatters neighbouring ranks. Bring
    // the two chasers in only once their outline has come together.
    let age = show.flight % FIGURE_SECONDS;
    let hold = progress(((age - TRANSIT) / 2.).clamp(0., 1.))
        * progress(((FIGURE_SECONDS - age) / 2.).clamp(0., 1.));
    let u = rank as f32 / COUNT as f32;
    let forward = crest(bar * 0.5 - u * 2.) * hold;
    let reverse = crest(bar * 0.75 + u * 3.) * hold;
    let peak = (wave * (1. - 0.52 * hold))
        .max(forward)
        .max(reverse * (0.48 + 0.52 * audio.sparkle));
    let hue = beat / 32. + show.program as f32 * 0.17 + xy.x * 0.38 + xy.y * 0.24;
    let color = base
        .lerp_to_gamma(spectrum(hue), 0.55 + 0.21 * level)
        .lerp_to_gamma(spectrum(hue + 0.28), wave * 0.8)
        .lerp_to_gamma(spectrum(beat / 16. + 0.12), forward)
        .lerp_to_gamma(spectrum(beat / 16. + 0.62), reverse);
    let brightness = 0.36
        + 0.18 * level
        + 0.11 * audio.pulse
        + peak.sqrt() * (0.66 + 0.33 * level + 0.42 * audio.pulse);
    Led {
        color,
        peak,
        brightness,
    }
}

impl Rig<'_> {
    pub(super) fn swarm(&self, mesh: &mut Mesh, gain: f32, levels: [f32; 2]) {
        let scale = (self.sky.height() * 0.83).min(self.axes.x * 0.76);
        let origin = self.sky.center();
        let view = View::at(self.show.flight);
        let mut lights = std::array::from_fn::<_, COUNT, _>(|i| {
            let (point, base, rank) = drone(self.show.flight, i, self.show.program);
            let (xy, depth) = view.project(point);
            let level = stereo_level(xy.x, levels);
            let led = illuminate(xy, base, rank, self.show, self.lights, level);
            let pos = origin + xy * scale;
            (pos, depth, led)
        });
        lights.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        for (pos, depth, led) in lights {
            let power = gain * depth.powi(2) * led.brightness;
            let radius = (scale / 320.).clamp(0.82, 2.4)
                * depth
                * (2.65 + led.peak * (1.3 + 0.8 * self.lights.sparkle));
            let color = led.color.additive();
            halo(
                mesh,
                pos,
                radius * (4.2 + 1.6 * led.peak),
                color.gamma_multiply((0.18 * power).min(0.55)),
            );
            halo(
                mesh,
                pos,
                radius * 1.88,
                color.gamma_multiply(power.min(1.)),
            );
            halo(
                mesh,
                pos,
                radius * 0.84,
                led.color
                    .lerp_to_gamma(Color32::WHITE, 0.65 + 0.35 * led.peak)
                    .gamma_multiply((power * 1.35).min(1.)),
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_flight_keeps_depth_and_holds_each_figure() {
        for program in 0..PROGRAMS {
            let projected = |time, i| View::at(time).project(drone(time, i, program).0);
            for step in 0..FIGURES {
                let time = step as f32 * FIGURE_SECONDS;
                let mut near = 0.0_f32;
                let mut far = f32::INFINITY;
                for i in 0..COUNT {
                    let (p, z) = projected(time + 20.0, i);
                    near = near.max(z);
                    far = far.min(z);
                    assert!(p.is_finite() && z > 0.0);
                    let held = drone(time + 20.0, i, program).0;
                    let later = drone(time + 29.0, i, program).0;
                    assert_eq!((held.xy, held.z), (later.xy, later.z));
                    let mut last = projected(time, i).0;
                    for tick in 1..=120 {
                        let pos = projected(time + tick as f32 * 0.25, i).0;
                        assert!((pos - last).length() < 0.045);
                        last = pos;
                    }
                }
                assert!(near - far > 0.04);
            }
        }
    }

    #[test]
    fn each_held_figure_turns_slowly_from_one_side_to_the_other() {
        let edge = Point {
            xy: egui::vec2(0.6, 0.0),
            z: 0.0,
        };
        for step in 0..FIGURES {
            let start = step as f32 * FIGURE_SECONDS;
            let depth = |age| View::at(start + age).project(edge).1;
            let direction = if step % 2 == 0 { 1.0 } else { -1.0 };
            assert!((depth(29.0) - depth(17.0)) * direction > 0.2);
            assert!((depth(22.5) - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn chasers_follow_drawing_order_after_route_optimization() {
        for program in 0..PROGRAMS {
            for formation in choreography(program) {
                let mut ranks = formation.map(|(_, _, rank)| rank);
                ranks.sort_unstable();
                assert_eq!(ranks, std::array::from_fn(|i| i));
            }
        }
        let led = |beats, rank| {
            let show = super::super::Show {
                flight: 20.,
                beats,
                ..Default::default()
            };
            illuminate(
                egui::vec2(0.31, 0.),
                Color32::WHITE,
                rank,
                &show,
                Lights::default(),
                0.6,
            )
        };
        // Two forward crests travel ten drawing positions per beat.
        assert_eq!(led(0., 0).peak, 1.);
        assert!(led(0., 10).peak < 0.5);
        assert_eq!(led(1., 10).peak, 1.);
        assert!(led(1., 0).peak < 0.5);
        assert_ne!(led(0., 0).color, led(4., 40).color);
        assert!(led(1., 10).brightness > led(0., 10).brightness);
    }

    #[test]
    fn motion_ramps_up_and_down_without_a_jump() {
        assert_eq!(progress(0.0), 0.0);
        assert_eq!(progress(0.5), 0.5);
        assert_eq!(progress(1.0), 1.0);
        assert!(progress(0.05) < 0.005);
        assert!(progress(0.95) > 0.995);
        for tick in 1..=1000 {
            let t = tick as f32 / 1000.0;
            let delta = progress(t) - progress(t - 0.001);
            assert!((0.0..0.0014).contains(&delta));
        }
    }
}
