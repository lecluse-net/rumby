//! Silhouettes built in body space (100 units from sole to crown).
use super::club::{Club, ease};
mod steps;
use eframe::egui::{self, Color32, Mesh, Pos2, Vec2, vec2};
use std::f32::consts::{PI, TAU};
use steps::{Arm, Steps};
use vello_cpu::{
    RenderContext, RenderMode,
    color::AlphaColor,
    kurbo::{Affine, BezPath, Ellipse, Shape},
};

const ROWS: [usize; 3] = [8, 7, 2];
const COUNT: usize = ROWS[0] + ROWS[1] + ROWS[2];

// Render history belongs to this viewport, like its crowd texture. It never
// changes the music clock or the positions of feet and shoulders.
#[derive(Clone, Default)]
struct Gestures {
    seconds: Option<f32>,
    arms: [[Arm; 2]; COUNT],
}

fn crowd_id(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::new(("rumby-crowd", viewport))
}

pub(super) fn release(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.data_mut(|d| {
        d.remove::<egui::TextureHandle>(crowd_id(viewport));
        d.remove::<Gestures>(crowd_id(viewport));
    });
}

impl Club<'_> {
    pub(super) fn audience(&self, ui: &egui::Ui, power: f32) {
        if power <= 0. || !self.frame.is_positive() {
            return;
        }
        let ctx = ui.ctx();
        let key = crowd_id(ctx.viewport_id());
        let mut history = ctx
            .data(|d| d.get_temp::<Gestures>(key))
            .unwrap_or_default();
        let image = self.render_crowd(ctx.pixels_per_point(), &mut history);
        ctx.data_mut(|d| d.insert_temp(key, history));
        let options = egui::TextureOptions::LINEAR;
        let texture = if let Some(mut handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key))
        {
            handle.set(image, options);
            handle
        } else {
            let handle = ctx.load_texture("rumby-crowd", image, options);
            ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
            handle
        };
        // Apply opacity to the flattened crowd, including its rim light, once.
        // Narrow strips interpolate the lyric fade without touching the pixels.
        let mut mesh = Mesh::with_texture(texture.id());

        let bounds = self.crowd_bounds();
        let focus = 1. - self.stage.instrumental;
        let cols = if focus == 0. { 1 } else { 48 };
        for col in 0..cols {
            let u = |i| i as f32 / cols as f32;
            let uv = egui::Rect::from_min_max(egui::pos2(u(col), 0.), egui::pos2(u(col + 1), 1.));
            let rect = egui::Rect::from_min_max(
                bounds.lerp_inside(uv.min.to_vec2()),
                bounds.lerp_inside(uv.max.to_vec2()),
            );
            mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
        }
        for v in &mut mesh.vertices {
            // Keep feet and bodies visible in the pit. Only soften the upper
            // central area behind the words.
            let center = 1. - ease(((2. * v.uv.x - 1.).abs() - 0.36) / 0.38);
            let gain = 1. - focus * center * (0.90 - 0.64 * v.uv.y);
            v.color = Color32::from_white_alpha((255. * power * gain).round() as u8);
        }
        ui.painter_at(self.frame).add(egui::Shape::mesh(mesh));
    }

    fn crowd_bounds(&self) -> egui::Rect {
        let mut rect = self.frame;
        rect.min.y += rect.height() * 0.32;
        rect
    }

    #[cfg(test)]
    pub(super) fn audience_image(&self, pixels_per_point: f32) -> egui::ColorImage {
        self.render_crowd(pixels_per_point, &mut Gestures::default())
    }

    fn render_crowd(&self, pixels_per_point: f32, history: &mut Gestures) -> egui::ColorImage {
        let now = self.stage.show.seconds;
        let dt = history
            .seconds
            .replace(now)
            .map(|last| now - last)
            .filter(|dt| *dt >= 0.);
        let mut arms = history.arms.iter_mut();
        let bounds = self.crowd_bounds();
        let density = pixels_per_point
            .min(1600. / bounds.width())
            .min(1000. / bounds.height());
        let [w, h] =
            [bounds.width() * density, bounds.height() * density].map(|n| n.ceil().max(1.) as u16);
        let mut canvas = RenderContext::new(w, h);
        let mut image = egui::ColorImage::filled([w as usize, h as usize], Color32::TRANSPARENT);
        let groove = self.stage.show.groove;
        let beat = groove.motion;
        let frame_height = self.frame.height() * density;
        let steps = Steps::for_style(self.stage.show.style);
        let mut skin = Skin::default();

        // A permanent horseshoe leaves the middle clear above the dance floor.
        // The two close spectators frame the scene from the edges.
        for (row, count) in ROWS.into_iter().enumerate() {
            for i in 0..count {
                let id = i + row * 23;
                let seed = id as f32 * 2.39996;
                let x = [-0.89, -0.77, -0.935][row]
                    + [0.255, 0.255, 1.87][row] * i as f32
                    + 0.024 * (seed * 2.7).sin();
                let height =
                    [0.213, 0.363, 0.72][row] * (1. + 0.08 * seed.sin()) * (0.89 + 0.20 * x.abs());
                let scale = height * frame_height / 100.;
                let y = [0.848, 0.941, 1.49][row] + 0.024 * seed.cos() + 0.030 * x * x;
                let base = ((self.at(x, y) - bounds.min) * density).to_pos2();
                let hue = self.colors[if x > 0. { 0 } else { 1 }];
                let key = self.colors[2].lerp_to_gamma(hue, 0.54);
                let shadow =
                    Color32::from_rgb(6, 4, 14).lerp_to_gamma(hue, [0.19, 0.055, 0.01][row]);
                let rim = 0.40 + 0.24 * groove.accent + 0.14 * (seed + beat * PI / 2.).sin();
                let dancer = Dancer {
                    base,
                    scale,
                    id,
                    seed,
                    shadow,
                    rim: shadow.lerp_to_gamma(key.lerp_to_gamma(Color32::WHITE, 0.23), rim),
                    side: -x.signum(),
                    time: beat + (id % 4) as f32 * 2. + 0.065 * seed.cos(),
                    legs: row != 2,
                    steps,
                };
                if row == 1 {
                    canvas.set_transform(Affine::IDENTITY);
                    canvas.set_paint(AlphaColor::from_rgba8(0, 0, 0, 112));
                    canvas.fill_path(
                        &Ellipse::new(
                            (base.x as f64, base.y as f64),
                            (scale as f64 * 19., scale as f64 * 1.7),
                            0.,
                        )
                        .to_path(0.25),
                    );
                }
                let mut pose = dancer.pose(groove.bass, groove.accent);
                pose.limit_arms(dt, arms.next().unwrap());
                dancer.draw(&mut canvas, &mut skin, pose, groove.bass);
            }
        }
        canvas.flush();
        canvas.render_to_buffer(image.as_raw_mut(), w, h, RenderMode::OptimizeSpeed);
        image
    }
}

struct Dancer {
    base: Pos2,
    scale: f32,
    id: usize,
    seed: f32,
    shadow: Color32,
    rim: Color32,
    side: f32,
    time: f32,
    legs: bool,
    steps: Steps,
}

// The tempo clock alone doesn't tell us where the downbeat falls. Steer
// the dancers toward kick onsets without jumping or moving time backwards.
#[derive(Clone, Copy, Default)]
pub(super) struct Groove {
    motion: f32,
    tempo: f32,
    double_tempo: bool,
    correction: f32,
    previous: f32,
    elapsed: f32,
    since_hit: f32,
    kick_peak: f32,
    accent: f32,
    locked: bool,
    bass: f32,
    envelope: f32,
    hit: f32,
}

impl Groove {
    pub(super) fn advance(&mut self, dt: f32, bpm: f32, pulse: f32, bass: [f32; 2]) {
        if dt <= 0. || bpm <= 0. {
            return;
        }
        // Do not race through a missed gesture after a stalled frame.
        let dt = dt.min(0.083);
        // Fold double-time estimates before easing the cadence, so crossing
        // the threshold never halves the step rate in a single frame.
        self.double_tempo = bpm > 190. || (self.double_tempo && bpm > 172.);
        let division = if self.double_tempo { 2. } else { 1. };
        let cadence = bpm / division;
        if self.tempo == 0. {
            self.tempo = cadence;
        }
        self.tempo += (cadence - self.tempo) * (1. - (-dt / 0.7).exp());
        let step = dt * self.tempo * division / 60.;
        let low = (bass[0] + bass[1]) * 0.5;
        let onset = low > 0.20 && pulse > 0.35 && pulse - self.previous > 0.18;
        self.since_hit = if onset { 0. } else { self.since_hit + step };
        // A short kick can peak a few frames after its onset. Carry its
        // strength into the next step so sparse kicks still drive full poses.
        if onset {
            self.kick_peak = 0.;
        }
        if (self.locked || onset) && self.since_hit < 0.22 {
            self.kick_peak = self.kick_peak.max(ease((low - 0.18) / 0.39));
        }
        let carry = self.kick_peak * (1. - ease((self.since_hit - 0.75) / 0.45));
        let level = ease((low - 0.18) / 0.48).max(carry);
        // A sustained low note can outlast the drums. Leave room for
        // syncopation before settling down, and keep counting through it.
        let break_amount = if self.locked {
            ease((self.since_hit - 2.) / 2.)
        } else {
            0.
        };
        // Two smoothing stages ease both ends of a change of gait. A full
        // change reaches 90% in ~1.6 s rising and ~2 s falling. The short
        // kick accent below bypasses this transition.
        let target = level * (1. - 0.72 * break_amount);
        let tau = if target > self.envelope { 0.41 } else { 0.51 };
        let blend = 1. - (-dt / tau).exp();
        self.envelope += (target - self.envelope) * blend;
        self.bass += (self.envelope - self.bass) * blend;
        self.elapsed += step;
        let delta = self.correction * (1. - (-step * 4.).exp());
        let delta = delta.clamp(-step * 0.16, step * 0.16);
        self.correction -= delta;
        self.motion += (step + delta) / division;
        self.hit *= (-dt * 10.).exp();
        if onset {
            self.hit = self.hit.max(pulse * ease((low - 0.15) / 0.31));
            let phase = self.motion * division;
            let error = phase.round() - phase;
            // Do not chase double kicks and syncopated subdivisions.
            if !self.locked || self.elapsed > 2.5 || (self.elapsed > 0.64 && error.abs() < 0.28) {
                self.correction = error;
                self.elapsed = 0.;
                self.locked = true;
            }
        }
        self.accent += (self.hit - self.accent) * (1. - (-dt / 0.035).exp());
        self.previous = pulse;
    }
}

impl Dancer {
    fn draw(&self, canvas: &mut RenderContext, skin: &mut Skin, pose: steps::Pose, bass: f32) {
        let drive = 0.10 + 0.90 * bass;
        let hip = pose.hip;
        let chest = pose.chest;
        let head = pose.head;
        let broad = self.id.is_multiple_of(3) || self.id % 7 == 1;
        let width = pose.width(broad);
        skin.path.truncate(0);
        skin.scale = self.scale;
        for sign in [-1., 1.] {
            if self.legs {
                let (thigh, knee, ankle, foot) = pose.leg(sign);
                let radius = if broad { 1.12 } else { 1. };
                skin.limb(
                    thigh,
                    knee,
                    ankle,
                    [5.25, 4.7, 2.9, 3.55, 1.8].map(|r| r * radius),
                );
                let shoe = |along, down| ankle + foot * along + vec2(0., down);
                skin.stroke(&[
                    (shoe(-2.4, 0.85), 0.),
                    (shoe(-1.6, 0.78), 1.85),
                    (shoe(0., 0.9), 2.13),
                    (shoe(4.5, 1.54), 1.4),
                    (shoe(6.6, 2.), 0.),
                ]);
            }
            let (shoulder, elbow, wrist, hand) = pose.arm(broad, sign);
            // The clavicle and deltoid are part of the torso silhouette.
            // Overlap the upper arm along its axis, even at full extension.
            let axis = (elbow - shoulder).normalized();
            skin.stroke(&[
                (chest, 4.2),
                (chest + (shoulder - chest) * 0.56, 3.9),
                (shoulder, 3.65),
                (shoulder + axis * 2.7, 3.43),
                (shoulder + axis * 5., 2.65),
            ]);
            skin.limb(shoulder, elbow, wrist, [3.55, 3.05, 2.09, 2.34, 1.27]);
            skin.hand(
                wrist,
                hand,
                sign,
                (self.id + usize::from(sign > 0.)) % 3,
                pose.pointing(sign),
            );
        }
        let waist = if broad { 9.3 } else { 6.25 };
        let spine = |t: f32| chest + (hip - chest) * t;
        let hem = if !broad && self.id % 5 == 2 {
            1.43
        } else {
            1.1
        };
        skin.stroke(&[
            (spine(-0.14), 0.),
            (spine(-0.065), width * 0.69),
            (spine(0.035), width * 0.97),
            (spine(0.14), width * 0.97),
            (spine(0.32), width * 0.86),
            (spine(0.62), waist),
            (spine(0.93), 9.2),
            (spine(hem), if hem > 1.2 { 13.1 } else { 8.55 }),
            (spine(hem + 0.08), 4.6),
            (spine(hem + 0.10), 0.),
        ]);
        skin.stroke(&[
            (chest + vec2(0., 4.), 5.6),
            (chest, 5.1),
            (chest + (head - chest) * 0.39, 3.0),
            (head, 3.45),
        ]);
        skin.head(head, self.seed, self.time, self.id % 6, drive, pose.turn);

        // A single backlit contour for the entire silhouette. All skin and
        // clothing occlude the light at overlaps, including hair and fingers.
        let light = vec2(self.side * 0.62, -0.46) * self.scale.clamp(1.0, 5.0);
        for (origin, color) in [(self.base + light, self.rim), (self.base, self.shadow)] {
            canvas.set_transform(Affine::translate((origin.x as f64, origin.y as f64)));
            canvas.set_paint(AlphaColor::from_rgb8(color.r(), color.g(), color.b()));
            canvas.fill_path(&skin.path);
        }
    }
}

// Reuse outline buffers for the entire crowd.
#[derive(Default)]
struct Skin {
    path: BezPath,
    right: Vec<(f64, f64)>,
    scale: f32,
}

impl Skin {
    // Smooth both the spine and the muscle profile with the same cubic spline.
    // The local tangent gives the edge normal throughout the bend.
    fn stroke(&mut self, knots: &[(Vec2, f32)]) {
        self.right.clear();
        let steps = if self.scale > 3. { 4 } else { 2 };
        for i in 0..knots.len() - 1 {
            let (a, ra) = knots[i.saturating_sub(1)];
            let (b, rb) = knots[i];
            let (c, rc) = knots[i + 1];
            let (d, rd) = knots[(i + 2).min(knots.len() - 1)];
            let m = (c - a) * 0.5;
            let n = (d - b) * 0.5;
            let k = (c - b) * 3. - m * 2. - n;
            let l = (b - c) * 2. + m + n;
            for j in usize::from(i > 0)..=steps {
                let t = j as f32 / steps as f32;
                let p = b + (m + (k + l * t) * t) * t;
                let normal = (m + (2. * k + 3. * l * t) * t).normalized().rot90();
                let radius = rb
                    + (rc - rb) * (3. - 2. * t) * t * t
                    + 0.5 * t * (1. - t) * ((rc - ra) * (1. - t) - (rd - rb) * t);
                // Give every closed contour the same winding. A non-zero
                // fill merges intersecting shoulders, fingers, hair and limbs.
                let edge = |sign: f32| {
                    let v = (p + normal * (sign * radius.max(0.))) * self.scale;
                    (v.x as f64, v.y as f64)
                };
                if self.right.is_empty() {
                    self.path.move_to(edge(-1.));
                } else {
                    self.path.line_to(edge(-1.));
                }
                self.right.push(edge(1.));
            }
        }
        for &p in self.right.iter().rev() {
            self.path.line_to(p);
        }
        self.path.close_path();
    }

    fn limb(
        &mut self,
        start: Vec2,
        joint: Vec2,
        end: Vec2,
        [root, bulge, hinge, muscle, tip]: [f32; 5],
    ) {
        let upper = joint - start;
        let lower = end - joint;
        let a = upper.normalized();
        let b = lower.normalized();
        self.stroke(&[
            (start - a * root, 0.),
            (start - a * root * 0.65, root * 0.76),
            (start, root),
            (start + upper * 0.38, bulge),
            (joint - upper * 0.24, hinge * 1.14),
            (joint + (b - a) * 0.49, hinge),
            (joint + lower * 0.23, muscle),
            (joint + lower * 0.46, muscle * 0.92),
            (end - lower * 0.09, tip),
            (end, tip),
            (end + b * tip, 0.),
        ]);
    }

    fn hand(&mut self, wrist: Vec2, forward: Vec2, sign: f32, gesture: usize, point: f32) {
        let across = forward.rot90() * sign;
        let knuckle = wrist + forward * 4.;
        self.stroke(&[
            (wrist - forward * 0.6, 1.26),
            (wrist + forward * 1.3, 1.63),
            (knuckle - forward * 0.8, 1.93),
            (knuckle, 1.75),
            (knuckle + forward * 1.2, 0.),
        ]);
        self.stroke(&[
            (wrist + forward, 0.77),
            (wrist + forward * 2.55 + across * 1.66, 0.86),
            (knuckle + across * 2.55, 0.48),
            (knuckle + across * 2.84 + forward * 0.5, 0.),
        ]);
        for i in 0..4 {
            let offset = 1.5 - i as f32;
            let p = knuckle + across * offset * 0.9;
            let length = if gesture == 0 || (gesture == 1 && i == 0) {
                [3.37, 3.72, 3.29, 2.51][i]
            } else {
                1.12
            };
            let length = egui::lerp(length..=if i == 0 { 4.3 } else { 0.8 }, point);
            let v = (forward + across * offset * (0.15 - 0.1 * point)) * length;
            self.stroke(&[
                (p - forward * 0.66, 0.55),
                (p + v * 0.44, 0.48),
                (p + v * 0.91, 0.37),
                (p + v, 0.),
            ]);
        }
    }

    fn head(&mut self, head: Vec2, seed: f32, beat: f32, style: usize, drive: f32, facing: f32) {
        let p = |x, y| head + vec2(x, y);
        self.stroke(&[
            (p(0., -7.5), 0.),
            (p(0., -6.92), 3.12),
            (p(0., -5.), 5.13),
            (p(0., -2.), 5.78),
            (p(0., 1.3), 5.24),
            (p(0., 4.5), 4.1),
            (p(0., 6.), 2.3),
            (p(0., 6.4), 0.),
        ]);
        let side = seed.cos().signum();
        let wind =
            drive * (3. * (beat * PI - 1.15).sin() * side + 1.7 * (beat * PI * 0.5 + seed).cos());
        let turn = facing + (1. - facing.abs()) * (beat * PI / 4. + seed).sin();
        // A cheek and the bridge of the nose emerge as the head turns.
        let x = turn * 5.25;
        self.stroke(&[
            (p(0.79 * x, -2.8), 1.2),
            (p(x, 0.2), 1.28),
            (p(1.09 * x, 1.), 1.12),
            (p(0.93 * x, 1.52), 0.79),
            (p(0.79 * x, 3.8), 0.42),
        ]);
        match style {
            0 => self.stroke(&[
                (p(-side * 2., -10.9), 0.),
                (p(-side * 2., -10.), 2.4),
                (p(-side * 2., -7.), 3.8),
                (p(-side * 2., -5.), 3.),
                (p(-side * 2., -3.), 0.),
            ]),
            1 | 4 => {
                let length = if style == 1 { 10. } else { 21. };
                for i in -2..=2 {
                    let x = i as f32;
                    let tip = p(x * 3.35 + wind, length + 1.7 * (x + seed).cos());
                    self.stroke(&[
                        (p(x * 1.52, -4.5), 1.65),
                        (p(x * 2., 0.), 2.07),
                        (p(x * 2.23 + wind * 0.36, length * 0.48), 2.5),
                        (tip - vec2(1.5, length * 0.22), 1.91),
                        (tip, 0.),
                    ]);
                }
            }
            2 => self.stroke(&[
                (p(-side * 3., -4.), 2.6),
                (p(-side * 6.2, -2.5), 3.),
                (p(-side * 7.6 + wind * 0.32, 4.), 2.64),
                (p(-side * 9.7 + wind, 10.), 2.1),
                (p(-side * 12.7 + wind, 14.), 0.),
            ]),
            3 => {
                for i in 0..13 {
                    let angle = i as f32 * TAU / 13.;
                    let center =
                        p(0., -2.6) + Vec2::angled(angle) * (4.7 + 0.38 * (angle * 5.).cos());
                    let at = |y| center + vec2(0., y);
                    self.stroke(&[
                        (at(-2.8), 0.),
                        (at(-1.6), 2.29),
                        (center, 2.8),
                        (at(1.6), 2.29),
                        (at(2.8), 0.),
                    ]);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_lock_to_offset_kicks_without_jumps_or_following_double_hits() {
        let mut groove = Groove::default();
        let step = 1. / 60.;
        let mut last = 0.;
        for i in 1..360 {
            let pulse = f32::from(matches!(i % 60, 22 | 32));
            groove.advance(step / 2., 120., pulse, [0.65; 2]);
            let time = groove.motion;
            assert!((0.71 * step..1.29 * step).contains(&(time - last)));
            if i > 180 && i % 60 == 22 {
                assert!((time - time.round()).abs() < 0.01);
                assert!(groove.hit == 1. && groove.accent > 0.);
            }
            last = time;
        }
        let frozen = (groove.motion, groove.accent);
        groove.advance(0., 120., 1., [0.; 2]);
        assert_eq!((groove.motion, groove.accent), frozen);
    }

    fn dancer(steps: Steps) -> Dancer {
        Dancer {
            base: Pos2::ZERO,
            scale: 1.,
            id: 0,
            seed: 0.,
            shadow: Color32::BLACK,
            rim: Color32::WHITE,
            side: 1.,
            time: 0.,
            legs: true,
            steps,
        }
    }

    #[test]
    fn bass_changes_the_motion_even_at_constant_tempo() {
        let mut groove = Groove::default();
        for _ in 1..=120 {
            groove.advance(1. / 60., 120., 0., [0.85; 2]);
        }
        let dancer = dancer(Steps::Club);
        let strong = dancer.pose(groove.bass, 1.);
        let held = groove.bass;
        groove.advance(0.05, 120., 0., [0.; 2]);
        assert!(groove.bass > 0.9 * held);
        for _ in 124..=360 {
            groove.advance(1. / 60., 120., 0., [0.12; 2]);
        }
        let quiet = dancer.pose(groove.bass, 1.);
        assert!((strong.hip - quiet.hip).length() > 2.);
        assert!(groove.bass < 0.01);
    }

    #[test]
    fn dancers_slow_down_in_a_break_and_recover_on_the_same_clock() {
        let mut groove = Groove::default();
        let mut d = dancer(Steps::Disco);
        let mut history = [Arm::default(); 2];
        let mut last = d.pose(0., 0.);
        let mut travel = [0.; 3];
        let dt = 60. / 128. / 30.;
        for (section, distance) in travel.iter_mut().enumerate() {
            for frame in 0..240 {
                let pulse = (-4.8 * (frame % 30) as f32 / 30.).exp();
                let bass = if section == 1 {
                    0.13
                } else {
                    0.46 + 0.4 * pulse
                };
                // Leave the same pulse and tempo in the quiet section.
                groove.advance(dt, 128., pulse, [bass; 2]);
                d.time = groove.motion;
                let mut pose = d.pose(groove.bass, groove.accent);
                pose.limit_arms(Some(dt), &mut history);
                if frame >= 120 {
                    *distance += (pose.hip - last.hip).length();
                    for side in [-1., 1.] {
                        *distance += (pose.arm(false, side).2 - last.arm(false, side).2).length();
                    }
                }
                last = pose;
            }
        }
        let [before, quiet, after] = travel;
        assert!(quiet > 0. && before.min(after) > 3. * quiet, "{travel:?}");
        assert!((groove.motion - 24.).abs() < 0.05);
    }

    #[test]
    fn a_sustained_bass_note_does_not_replace_missing_kicks() {
        let mut groove = Groove::default();
        for beat in 0..19 {
            for frame in 0..30 {
                let pulse = f32::from(frame == 0 && !(5..14).contains(&beat));
                groove.advance(60. / 128. / 30., 128., pulse, [0.8; 2]);
            }
            match beat {
                4 | 5 | 18 => assert!(groove.bass > 0.85),
                13 => assert!(groove.bass < 0.35),
                _ => {}
            }
        }
    }

    #[test]
    fn club_tempos_keep_each_beat_and_fold_only_double_time() {
        for (bpm, rate) in [
            (84., 1.4),
            (120., 2.),
            (128., 128. / 60.),
            (150., 2.5),
            (180., 3.),
            (240., 2.),
        ] {
            let mut groove = Groove::default();
            for frame in 0..180 {
                let last = groove.bass;
                let level = if frame < 90 { 1. } else { 0. };
                groove.advance(1. / 60., bpm, 0., [level; 2]);
                assert!((groove.bass - last).abs() <= 1. / 60. + 0.00001);
            }
            assert!((groove.motion - 3. * rate).abs() < 0.001);
            let before = groove.motion;
            groove.advance(0.45, bpm, 1., [1.; 2]);
            assert!(groove.motion - before <= rate * 0.084);
        }
    }

    #[test]
    fn short_kicks_drive_the_steps_even_with_faster_treble_and_metadata() {
        use super::super::{Lights, Show};
        let mut show = Show::default();
        show.style.bpm = 160.;
        let mut previous = 0.;
        for frame in 0..480 {
            let kick = frame % 30 == 0;
            let high = f32::from(frame % 10 == 5);
            let lights = Lights {
                pulse: f32::from(kick),
                bass: [if kick { 0.68 } else { 0.05 }; 2],
                sparkle: high,
                treble: [high; 2],
                kick_bpm: (frame >= 90).then_some(120.),
                ..Default::default()
            };
            show.advance(1, frame as f64 / 60., [high; 2], lights);
            let groove = show.groove;
            if frame >= 360 {
                assert!(groove.bass > 0.82, "frame {frame}, bass {}", groove.bass);
                if kick {
                    assert!((groove.motion - groove.motion.round()).abs() < 0.02);
                    assert!((groove.motion - previous - 1.).abs() < 0.02);
                }
                if frame % 30 == 2 {
                    assert!(groove.accent > 0.5);
                }
                if frame % 30 == 15 {
                    assert!(groove.accent < 0.15);
                }
            }
            if kick {
                previous = groove.motion;
            }
        }
    }

    #[test]
    fn weak_transients_cannot_reset_the_beat_or_trigger_a_dip() {
        let mut groove = Groove::default();
        for frame in 0..180 {
            let pulse = f32::from(frame % 8 == 3);
            groove.advance(1. / 60., 120., pulse, [0.13; 2]);
        }
        assert!(!groove.locked);
        assert_eq!((groove.bass, groove.accent), (0., 0.));
        assert!((groove.motion - 6.).abs() < 0.001);
    }

    #[test]
    fn changes_of_pace_take_one_to_three_seconds_but_accents_are_immediate() {
        for fps in [24, 30, 60, 120] {
            let dt = 1. / fps as f32;
            let mut groove = Groove::default();
            groove.advance(dt, 90., 0., [0.; 2]);
            for loud in [true, false] {
                let (from, to) = if loud { (90., 150.) } else { (150., 90.) };
                for frame in 0..3 * fps {
                    let pulse = f32::from(loud && (frame * 5) % (2 * fps) < 5);
                    groove.advance(dt, to, pulse, [f32::from(loud); 2]);
                    if loud && frame == 0 {
                        assert!(groove.accent > 0.1 && groove.bass < 0.02);
                    }
                    let pace = (groove.tempo - from) / (to - from);
                    let energy = if loud { groove.bass } else { 1. - groove.bass };
                    if frame + 1 == fps {
                        assert!((0.2..0.85).contains(&energy), "{fps} fps, {energy}");
                        assert!((0.5..0.85).contains(&pace));
                    }
                    if frame + 1 == 3 * fps {
                        assert!(energy > 0.94 && pace > 0.95, "{fps} fps, {energy} {pace}");
                    }
                }
            }
        }
    }

    #[test]
    fn arms_remain_connected_to_the_rib_cage_at_every_angle() {
        for style in [Steps::Club, Steps::Rock, Steps::Disco, Steps::Sway] {
            let mut d = dancer(style);
            for frame in 0..64 * 12 {
                d.time = frame as f32 / 12.;
                for broad in [false, true] {
                    let pose = d.pose(1., 0.);
                    let down = (pose.hip - pose.chest).normalized();
                    for side in [-1., 1.] {
                        let (socket, elbow, _, _) = pose.arm(broad, side);
                        let outward = down.rot90() * side;
                        let offset = socket - pose.chest;
                        assert!((0.6..0.8).contains(&(offset.dot(outward) / pose.width(broad))));
                        assert!((-0.6..3.5).contains(&offset.dot(down)));
                        assert!((elbow - socket).dot(outward) > 1.);
                    }
                }
            }
        }
    }

    #[test]
    fn shoulder_contours_are_filled_from_chest_to_elbow() {
        let mut d = dancer(Steps::Disco);
        d.base = egui::pos2(150., 272.);
        d.scale = 2.;
        let mut skin = Skin::default();
        let groove = Groove {
            bass: 1.,
            ..Default::default()
        };
        let mut canvas = RenderContext::new(300, 280);
        let mut image = egui::ColorImage::filled([300, 280], Color32::TRANSPARENT);
        for i in 0..128 {
            d.time = i as f32 * 0.5;
            let pose = d.pose(1., 0.);
            canvas.reset();
            d.draw(&mut canvas, &mut skin, pose, groove.bass);
            canvas.flush();
            canvas.render_to_buffer(image.as_raw_mut(), 300, 280, RenderMode::OptimizeSpeed);
            for side in [-1., 1.] {
                let (socket, elbow, _, _) = pose.arm(true, side);
                for (from, to) in [(pose.chest, socket), (socket, elbow)] {
                    for sample in 0..=32 {
                        let p = d.base + egui::lerp(from..=to, sample as f32 / 32.) * d.scale;
                        assert!(
                            image[(p.x as usize, p.y as usize)].a() > 240,
                            "gap at {:?} on count {}",
                            p,
                            d.time
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn planted_shoes_do_not_slide_through_a_bass_drop_or_a_change_of_step() {
        for style in [Steps::Club, Steps::Disco, Steps::Rock, Steps::Sway] {
            let mut d = dancer(style);
            let mut groove = Groove::default();
            let reference = d.pose(0., 0.);
            for frame in 0..3600 {
                let level = if frame % 180 < 120 { 0.92 } else { 0.06 };
                groove.advance(1. / 60., 128., 0., [level; 2]);
                d.time = groove.motion;
                let pose = d.pose(groove.bass, 0.);
                for side in [-1., 1.] {
                    let (_, _, ankle, shoe) = pose.leg(side);
                    let (_, _, planted, flat) = reference.leg(side);
                    if (ankle.y - planted.y).abs() < 0.0001 {
                        assert!((ankle - planted).length() < 0.001);
                        assert!((shoe - flat).length() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn phrases_preserve_support_and_joint_continuity() {
        let mut max_speed = 0.0_f32;
        for style in [Steps::Club, Steps::Disco, Steps::Rock, Steps::Sway] {
            for id in 0..3 {
                let mut d = dancer(style);
                d.id = id;
                d.seed = id as f32 * 2.39996;
                let mut last = d.pose(1., 0.);
                for i in 1..=128 * 40 {
                    d.time = i as f32 / 40.;
                    let pose = d.pose(1., 0.);
                    let [left, right] = [-1., 1.].map(|s| pose.leg(s).2);
                    assert!((left.y.max(right.y) + 3.1).abs() < 0.001);
                    assert!((pose.head - last.head).length() < 3.);
                    for side in [-1., 1.] {
                        let (shoulder, elbow, wrist, _) = pose.arm(false, side);
                        assert!(((elbow - shoulder).length() - 16.2).abs() < 0.001);
                        assert!((9.3..14.41).contains(&(wrist - elbow).length()));
                        let old = last.arm(false, side).2;
                        max_speed = max_speed.max((old - wrist).length() * 40.);
                    }
                    last = pose;
                }
            }
        }
        assert!(max_speed < 150., "peak wrist speed {max_speed}");
    }
}
