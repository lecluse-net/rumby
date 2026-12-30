//! Original beat-keyed poses for the silhouettes. Coordinates are in hundredths
//! of standing height. The feet share a stance across all dance phrases.
use super::ease;
use super::roster::Rhythm;
use eframe::egui::{Vec2, lerp, vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Move {
    Point,
    Roll,
    StepTouch,
    Reach,
    Jack,
    ToeTouch,
    TwoStep,
    #[cfg_attr(not(test), allow(dead_code))] // gesture gallery
    Shuffle,
    #[cfg_attr(not(test), allow(dead_code))] // gesture gallery
    ClubStep,
    Pull,
    Wave,
    Clap,
    #[cfg_attr(not(test), allow(dead_code))] // gesture gallery
    Sway,
    Skate,
    SideRock,
    Gather,
    Bounce,
    Shimmy,
    DoubleTap,
    HipSway,
    Lift,
    Pump,
    CrossStep,
}

use Move::*;

// Periodic cubic Hermite interpolation. A flat pair of keys is an exact
// hold (especially for a planted foot); there is no overshoot at extrema.
fn cycle<const N: usize>(time: f32, duration: f32, keys: &[[f32; N]]) -> [f32; N] {
    let n = keys.len();
    let t = time.rem_euclid(duration) * n as f32 / duration;
    let k = t.floor() as usize;
    let u = t.fract();
    let [a, b, c, d] = [n - 1, 0, 1, 2].map(|i| keys[(k + i) % n]);
    let slope = |l: f32, r: f32| if l * r > 0. { 2. * l * r / (l + r) } else { 0. };
    std::array::from_fn(|i| {
        let delta = c[i] - b[i];
        let m = slope(b[i] - a[i], delta);
        let n = slope(delta, d[i] - c[i]);
        b[i] + delta * u * u * (3. - 2. * u) + u * (1. - u) * (m * (1. - u) - n * u)
    })
}

#[derive(Clone, Copy)]
struct Foot {
    ankle: Vec2,
    pitch: f32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Arm {
    projected: Option<[Vec2; 3]>,
    upper: f32,
    lower: f32,
    projection: f32,
    point: f32,
    open: f32,
    wrist: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub hip: Vec2,
    pub chest: Vec2,
    pub head: Vec2,
    pub tilt: f32,
    pub turn: f32,
    pub look: f32,
    // Deliberate shoe travel relative to the locked stance, in body units.
    glide: [f32; 2],
    shoe_yaw: f32,
    measured: f32,
    knee_offset: [f32; 2],
    feet: [Foot; 2],
    arms: [Arm; 2],
}

impl Arm {
    // Coordinates in the shoulder frame. Motion towards the lens shortens
    // the projected segment without ever detaching it from the joint.
    fn vectors(self) -> [Vec2; 3] {
        self.projected.unwrap_or_else(|| {
            let up = self.upper.clamp(0.10, 3.03);
            let bend = (self.lower - up).clamp(-2.2, 2.1);
            let dir = |a: f32| vec2(a.sin(), a.cos());
            [
                dir(up) * 16.2,
                dir(up + bend) * (14.4 * self.projection),
                dir(up + 0.86 * bend + self.wrist),
            ]
        })
    }

    fn blend(self, next: Self, t: f32) -> Self {
        Self {
            projected: if self.projected.is_some() || next.projected.is_some() {
                let (a, b) = (self.vectors(), next.vectors());
                Some(std::array::from_fn(|i| lerp(a[i]..=b[i], t)))
            } else {
                None
            },
            upper: lerp(self.upper..=next.upper, t),
            lower: lerp(self.lower..=next.lower, t),
            projection: lerp(self.projection..=next.projection, t),
            point: lerp(self.point..=next.point, t),
            open: lerp(self.open..=next.open, t),
            wrist: lerp(self.wrist..=next.wrist, t),
        }
    }

    // Bound a fast sweep in torso space. Scaling both angular increments
    // together preserves the elbow bend and never shortens a bone.
    fn approach(self, next: Self, dt: f32) -> Self {
        if dt <= 0. {
            return self;
        }
        if self.projected.is_some() || next.projected.is_some() {
            let [a, b, _] = self.vectors();
            let [c, d, _] = next.vectors();
            let seconds = ((c - a).length() / 110.).max((c + d - a - b).length() / 165.);
            return if seconds > dt {
                self.blend(next, dt / seconds)
            } else {
                next
            };
        }
        let upper = (next.upper - self.upper).abs();
        let lower = (next.lower - self.lower).abs();
        let travel = 16.2 * upper + 14.4 * (lower + (next.projection - self.projection).abs());
        let duration = (upper / 5.6).max(lower / 8.2).max(travel / 182.);
        if duration <= dt {
            next
        } else {
            self.blend(next, dt / duration)
        }
    }
}

impl Pose {
    // Let two people mark the same step differently. Apply these habits
    // before accents and passes so a reach can still fully extend.
    #[cfg(test)]
    pub(super) fn carriage(&mut self, rhythm: Rhythm, lead: f32, t: f32) {
        match rhythm {
            Rhythm::Smooth => {
                for (arm, side) in self.arms.iter_mut().zip([-1., 1.]) {
                    arm.wrist += 0.24 * (t * PI * 0.5 - side * 0.5).sin();
                    arm.open = 0.55 + 0.45 * arm.open;
                }
            }
            Rhythm::Bouncy => {
                for arm in &mut self.arms {
                    arm.upper += 0.14;
                    arm.lower += 0.24;
                }
            }
            Rhythm::Grounded => {
                self.hip.y += 3.2;
                self.chest.y += 3.2;
                self.head.y += 3.2;
                for arm in &mut self.arms {
                    arm.upper *= 0.82;
                    arm.open *= 0.5;
                }
            }
            Rhythm::Crisp => {
                for arm in &mut self.arms {
                    arm.open *= 0.18;
                    arm.wrist *= 0.35;
                }
            }
            Rhythm::Relaxed => {
                // The free hand drifts back towards the hip.
                let arm = &mut self.arms[usize::from(lead < 0.)];
                arm.upper = lerp(arm.upper..=0.67, 0.58);
                arm.lower = lerp(arm.lower..=-0.74, 0.58);
                arm.open *= 0.4;
            }
        }
    }

    pub(super) fn tracked(v: [f32; 26], lead: f32, amount: f32, kick: f32, rhythm: Rhythm) -> Self {
        let scale = amount.min(1.);
        let grounded = if rhythm == Rhythm::Grounded { 1.8 } else { 0. };
        let hip = vec2(
            lead * v[0] * amount * 1.46,
            -47.5 + grounded + amount * (1.28 * v[1] + 0.8 * kick),
        );
        let lean = lead * (1.28 * v[2]).clamp(-10., 10.) * amount;
        let chest = hip + vec2(lean, -29. + 0.016 * lean * lean);
        let head = chest
            + vec2(
                lead * v[5].clamp(-6., 6.) * scale,
                -11.9 + (12. - v[6]).clamp(-2., 2.) * scale,
            );
        let mut pose = Self {
            hip,
            chest,
            head,
            tilt: lead * v[4].clamp(-3.8, 3.8) * scale,
            turn: lead * (v[3] / 12.).clamp(-0.85, 0.85) * scale,
            look: lead * (v[7] / 4.).clamp(-1., 1.) * scale,
            measured: 1.,
            knee_offset: [0.; 2],
            glide: [0.; 2],
            shoe_yaw: 0.,
            feet: [Foot {
                ankle: Vec2::ZERO,
                pitch: 0.,
            }; 2],
            arms: [Arm::default(); 2],
        };
        let down = (hip - chest).normalized();
        for (i, side) in [-1., 1.].into_iter().enumerate() {
            let k = if side * lead < 0. { 8 } else { 17 };
            let local = |j: usize| {
                let d = vec2(lead * v[j], v[j + 1]);
                vec2(d.dot(down.rot90()) * side, d.dot(down))
            };
            let mut upper = lerp(vec2(3.2, 15.4)..=local(k), scale);
            // Open the elbow in silhouette. In a frontal view a forearm
            // reaching towards the camera otherwise vanishes into the chest.
            upper.x = (upper.x + 3.8).max(3.2);
            // Carry the elbow out and up as the hand comes up, pivoting
            // about the socket. Keep the timing of the captured arm.
            let mut forearm = local(k + 2);
            let curl = ease((6. - forearm.y) / 17.);
            let lift = scale * curl * (0.36 + 0.18 * side * lead);
            let (sin, cos) = lift.sin_cos();
            upper = vec2(upper.x * cos + upper.y * sin, upper.y * cos - upper.x * sin);
            upper.x = upper.x.max(3.2);
            upper *= 16.2 / upper.length().max(16.2);
            let rest = match rhythm {
                Rhythm::Relaxed => vec2(-6., 8.),
                Rhythm::Bouncy => vec2(-8., -3.),
                Rhythm::Crisp if i == 0 => vec2(-7., -7.),
                _ => vec2(-2.6, 13.),
            };
            let depth = (14.4_f32.powi(2) - forearm.length_sq()).max(0.).sqrt();
            forearm.x += 0.48 * depth;
            forearm.y *= 1.22;
            let mut lower = lerp(rest..=forearm, scale);
            lower *= 14.4 / lower.length().max(14.4);
            let hand = (local(k + 4) + 0.4 * lower).normalized();
            pose.arms[i] = Arm {
                projected: Some([upper, lower, hand]),
                upper: upper.x.atan2(upper.y),
                open: if rhythm == Rhythm::Smooth { 0.72 } else { 0.36 },
                ..Default::default()
            };
            let lift = (1.42 * v[k + 7]).clamp(0., 15.) * scale;
            // The supporting foot must not follow changes in volume.
            // Leave clearance for shoes and flared trousers.
            let x = 1.22 * lead * v[k + 6] + side * 2.;
            pose.glide[i] = x - side * STANCE;
            pose.feet[i] = Foot {
                ankle: vec2(side * STANCE, -3.1 - lift),
                pitch: 0.42 * ease(lift / 5.),
            };
            let outward = (v[k + 8] * side * lead).clamp(-1.3, 6.);
            pose.knee_offset[i] = side * (1. + (outward - 1.) * scale);
        }
        pose
    }

    pub(super) fn transition(self, next: Self, t: f32) -> Self {
        let mut p = self.blend(next, ease(t));
        for i in 0..2 {
            let u = (2. * t - i as f32).clamp(0., 1.);
            let foot = &mut p.feet[i];
            let a = self.feet[i];
            let b = next.feet[i];
            let delta = (self.glide[i] - next.glide[i]).abs();
            let lift = (PI * u).sin().powi(2) * delta.min(5.);
            p.glide[i] = lerp(self.glide[i]..=next.glide[i], ease(u));
            foot.ankle = lerp(a.ankle..=b.ankle, ease(u)) - vec2(0., lift);
            foot.pitch = lerp(a.pitch..=b.pitch, ease(u)) + 0.06 * lift;
        }
        p
    }

    pub(super) fn face(&mut self, toward: f32) {
        self.turn = 0.56 * toward + 0.36 * self.turn;
        self.head.x += 1.7 * (toward - self.look);
        self.look = toward;
    }

    pub(super) fn limit_arms(&mut self, dt: Option<f32>, previous: &mut [Arm; 2]) {
        if let Some(dt) = dt {
            self.arms = std::array::from_fn(|i| previous[i].approach(self.arms[i], dt.min(0.083)));
        }
        *previous = self.arms;
    }

    // A musical cue changes the reach without interrupting the step.
    pub(super) fn accent(&mut self, highlight: Self, amount: f32) {
        let offset = self.hip - highlight.hip;
        self.chest = lerp(self.chest..=highlight.chest + offset, amount);
        self.head = lerp(self.head..=highlight.head + offset, amount);
        self.tilt = lerp(self.tilt..=highlight.tilt, amount);
        self.look = lerp(self.look..=highlight.look, amount);
        for (arm, target) in self.arms.iter_mut().zip(highlight.arms) {
            *arm = arm.blend(target, amount);
        }
    }

    pub(super) fn blend(self, next: Self, t: f32) -> Self {
        let mix = |a, b| lerp(a..=b, t);
        Self {
            hip: lerp(self.hip..=next.hip, t),
            chest: lerp(self.chest..=next.chest, t),
            head: lerp(self.head..=next.head, t),
            tilt: mix(self.tilt, next.tilt),
            turn: mix(self.turn, next.turn),
            look: mix(self.look, next.look),
            glide: std::array::from_fn(|i| mix(self.glide[i], next.glide[i])),
            shoe_yaw: mix(self.shoe_yaw, next.shoe_yaw),
            measured: mix(self.measured, next.measured),
            knee_offset: std::array::from_fn(|i| mix(self.knee_offset[i], next.knee_offset[i])),
            feet: std::array::from_fn(|i| {
                let (a, b) = (self.feet[i], next.feet[i]);
                Foot {
                    ankle: lerp(a.ankle..=b.ankle, t),
                    pitch: mix(a.pitch, b.pitch),
                }
            }),
            arms: std::array::from_fn(|i| self.arms[i].blend(next.arms[i], t)),
        }
    }

    pub(super) fn leg(&self, sign: f32) -> (Vec2, Vec2, Vec2, Vec2) {
        let Foot { ankle, pitch } = self.feet[usize::from(sign > 0.)];
        let thigh = self.hip + vec2(sign * (4.6 - 1.6 * self.turn.abs()), 0.);
        let axis = ankle - thigh;
        let bend = (24. * 24. - axis.length_sq() * 0.25).max(0.).sqrt();
        // Knees point toward the toes. A three-quarter view exposes the knee
        // lift and heel recovery that a frontal projection would hide.
        let turnout = 0.22 * sign * (1. - self.turn.abs()) + 0.59 * self.turn;
        let offset = self.knee_offset[usize::from(sign > 0.)];
        let bend_offset = (bend * turnout * (1. - self.measured) + offset).clamp(-bend, bend);
        let knee = (thigh + ankle) * 0.5 + axis.normalized().rot90() * bend_offset;
        // The torso can twist while the grounded shoe keeps its orientation.
        let toe = lerp(sign..=self.shoe_yaw.signum(), self.shoe_yaw.abs());
        let foot = vec2(toe * pitch.cos(), pitch.sin());
        (thigh, knee, ankle, foot)
    }

    pub(super) fn width(&self, broad: bool) -> f32 {
        (if broad { 10.5 } else { 8.8 }) * (0.99 - 0.25 * self.turn.abs())
    }

    pub(super) fn pointing(&self, sign: f32) -> f32 {
        self.arms[usize::from(sign > 0.)].point
    }

    pub(super) fn open_hand(&self, sign: f32) -> f32 {
        self.arms[usize::from(sign > 0.)].open
    }

    pub(super) fn arm(&self, broad: bool, sign: f32) -> (Vec2, Vec2, Vec2, Vec2) {
        let arm = self.arms[usize::from(sign > 0.)];
        // Derive the socket and both arm segments from the same rib cage
        // basis as the torso. Shoulder roll and elevation stay inside it.
        let down = (self.hip - self.chest).normalized();
        let outward = down.rot90() * sign;
        let elevation = arm.upper.clamp(0.10, 3.03);
        let lift = ease((elevation - 1.10) / 1.85);
        let socket = self.chest
            + outward * (self.width(broad) * 0.74)
            + down * (2.15 + sign * self.tilt * 0.32 - 1.40 * lift);
        let world = |v: Vec2| outward * v.x + down * v.y;
        let [upper, lower, palm] = arm.vectors();
        let elbow = socket + world(upper);
        let wrist = elbow + world(lower);
        let hand = world(palm);
        (socket, elbow, wrist, hand)
    }

    // Blend in body space first. Lock the lower sole, then bring the pelvis
    // within reach of both ankles without ever sliding the supporting shoe.
    pub(super) fn ground(&mut self) {
        let floor = self.feet[0].ankle.y.max(self.feet[1].ankle.y);
        for (foot, sign) in self.feet.iter_mut().zip([-1., 1.]) {
            foot.ankle.y += -3.1 - floor;
            let free = ease((-3.1 - foot.ankle.y) / 0.55);
            // The free foot can cross the centre line. Its anatomical side
            // still determines the heel it must return to.
            foot.ankle.x =
                lerp(sign * STANCE..=foot.ankle.x, free) + self.glide[usize::from(sign > 0.)];
            foot.pitch *= free;
        }
        self.fit_legs();
    }

    // The leading shoe advances in the first beat and the other follows
    // in the second. Subtract the body's travel to lock each planted shoe
    // to the floor in screen space, even with different dancer heights.
    pub(super) fn travel(&mut self, time: f32, stride: f32) {
        let phase = time.rem_euclid(2.);
        let body = ease(phase * 0.5);
        for (foot, sign) in self.feet.iter_mut().zip([-1., 1.]) {
            let swing = (phase - f32::from(sign * stride < 0.)).clamp(0., 1.);
            let lift = (swing * PI).sin().powi(2);
            foot.ankle = vec2(
                sign * STANCE + stride * (ease(swing) - body),
                -3.1 - 5.2 * lift,
            );
            foot.pitch = 0.31 * lift;
        }
        self.fit_legs();
    }

    fn fit_legs(&mut self) {
        let mut drop = 0_f32;
        for (foot, sign) in self.feet.iter().zip([-1., 1.]) {
            let hip_x = self.hip.x + sign * (4.6 - 1.6 * self.turn.abs());
            let dx = foot.ankle.x - hip_x;
            let reach = (48. * 48. - dx * dx).max(0.).sqrt();
            drop = drop.max(foot.ankle.y - self.hip.y - reach);
        }
        self.hip.y += drop;
        self.chest.y += drop;
        self.head.y += drop;
    }
}

const STANCE: f32 = 10.5;

impl Move {
    pub(super) fn side_step(t: f32, toward: f32, seed: f32, kick: f32) -> Pose {
        let mut step = TwoStep.pose(t + 1., toward, seed, kick);
        step.feet = [-1., 1.].map(|sign| Foot {
            ankle: vec2(sign * STANCE, -3.1),
            pitch: 0.,
        });
        // Different upper bodies can follow the same travelling feet.
        // Keep the inside elbow close as the two dancers pass.
        let hands = if seed.cos() > 0. { CrossStep } else { TwoStep };
        step.arms = [-1., 1.].map(|side| hands.gesture(t - 0.13 * seed.sin(), side * toward, seed));
        step.face(toward);
        step
    }

    pub(super) fn pose(self, t: f32, lead: f32, seed: f32, kick: f32) -> Pose {
        // The pelvis absorbs the landing, the sternum follows and the head
        // settles last. The three do not travel together like a rigid pole.
        let compression = |lag: f32| {
            cycle(
                t - lag,
                1.,
                &[[0.91], [1.], [0.69], [0.31], [0.06], [0.], [0.18], [0.54]],
            )[0]
        };
        let impact = compression(0.);
        // Transfer through centre while both soles are down. Peak over
        // the standing leg at mid-swing, then let the shoulders follow.
        let weight = (PI * t).sin();
        let slow = (PI * 0.5 * t).sin();
        let lag = (PI * (t - 0.12)).sin();
        let roll = (t * PI * 0.5 + seed).sin();
        let (swing, back) = (t * PI).sin_cos();
        // The second pulse stays on the same side before transferring.
        let double = slow * (0.82 + 0.18 * (TAU * t).cos());
        // Hip offset, rebound, lean from the waist, shoulder slope and yaw.
        let (shift, bounce, lean, tilt, turn) = match self {
            // Counterbalance the overhead reach with the opposite hip.
            Point => (-9.1 * slow, 4.9, 5.2 * slow, -3. * slow, 0.31 * slow),
            Roll => (5.2 * slow, 3.2, -2.2 * slow, 1.6 * lag, 0.24 * slow),
            StepTouch => (9. * slow, 3.8, 1.4 * slow, -1.7 * slow, 0.22 * slow),
            Reach => (6. * slow, 2.8, 3. * slow, -1.7 * slow, 0.28 * slow),
            Shuffle => (
                8.7 * weight,
                4.2,
                1.5 * lag,
                -1.6 * weight,
                0.32 * slow - 0.16 * weight,
            ),
            ClubStep => (7.2 * slow, 2.4, 1.4 * slow, 1.4 * lag, -0.29 * slow),
            TwoStep => (8. * weight, 3.6, 1.2 * lag, 1.6 * weight, -0.18 * lag),
            Jack => (
                4.6 * slow,
                4.8,
                1.5 * roll + 2. * impact,
                1.8 * lag,
                0.24 + 0.12 * slow,
            ),
            ToeTouch => (9. * slow, 2.5, 1.6 * slow, -1.3 * slow, -0.15 * slow),
            Pull => (7.4 * slow, 3., 1.6 * slow, 2. * slow, -0.34 * slow),
            Clap => (5.5 * slow, 3.5, 1.6 * slow, 0.6 * lag, 0.06 * slow),
            Wave => (5.7 * slow, 3.1, 3.4 * roll, 2.4 * roll, 0.25 * roll),
            Skate => (9.6 * slow, 2.8, 3.1 * slow, -2.4 * slow, 0.36 * slow),
            CrossStep => (8.7 * slow, 3.2, -1.1 * slow, 1.7 * slow, -0.34 * slow),
            SideRock => (8.8 * slow, 2.6, 2.2 * slow, -2.1 * slow, 0.35 * slow),
            Gather => (9.3 * slow, 3.6, 1.5 * slow, -2. * slow, 0.22 * slow),
            Bounce => (
                6. * double,
                3.5,
                1.2 + 1.5 * impact,
                1.4 * slow,
                0.26 * slow,
            ),
            HipSway => (8.4 * double, 1.7, -4.1 * double, -2. * slow, -0.23 * slow),
            Shimmy => (5.2 * slow, 2.1, -1.2 * lag, 3. * back, -0.28 * swing),
            DoubleTap => (9.2 * slow, 3.4, 1.3 * slow, 1.9 * slow, 0.24 * slow),
            Lift => (5.2 * slow, 4.3, 3. * roll, -1.6 * slow, 0.23 * roll),
            Pump => (8. * weight, 4.2, 1.2 * lag, -2. * lag, -0.22 * weight),
            // Some listeners mark the break with a nod or a shoulder roll
            // while others keep swaying from the waist.
            Sway if seed.cos() < -0.35 => (1.8 * slow, 2.2, 1.9 * impact, 0.9 * lag, 0.4 * roll),
            Sway if seed.sin() > 0. => (2.4 * lag, 1.1, -2.7 * lag, 2.2 * back, 0.28 * swing),
            Sway => (
                3.4 * slow + 1.5 * roll,
                1.45,
                2.4 * roll - 1.6 * slow,
                1.55 * slow,
                0.18 * roll,
            ),
        };
        // A lead accent every other beat keeps the rebound asymmetric.
        // The chest and head trail the hip by a fraction of a beat.
        let accent = 1. + 0.105 * weight + 0.08 * seed.cos();
        let depth = bounce * accent;
        // The clock anticipates the landing. The measured kick supplies
        // the extra knee flexion, even when it falls between two counts.
        let settle = |lag: f32| {
            let level = match self {
                Bounce => 1.7 + 1.2 * slow * slow,
                Skate => 2.6 + 1.8 * slow * slow,
                _ => 0.,
            };
            level + depth * (0.78 * compression(lag) + 0.32 * kick)
        };
        let hip = vec2(lead * shift, -48. + settle(0.));
        let chest = vec2(
            hip.x + lead * lean,
            -77. + 0.016 * lean * lean + settle(0.055) + 0.8 * impact,
        );
        let nod = match self {
            Jack | Pump => 1.7,
            Sway => 0.45,
            _ => 0.8,
        };
        // Spot the next direction before the shoulders arrive. Smaller
        // head movements on the shimmy let the shoulders move independently.
        let look = match self {
            SideRock | CrossStep | Skate => (PI * 0.5 * (t + 0.84)).sin(),
            Bounce | HipSway | Gather => 0.55 * slow,
            Shimmy => 0.6 * slow,
            _ => turn + (1. - turn.abs()) * (t * PI / 4. + seed).sin(),
        };
        let head = vec2(
            chest.x + lead * (0.4 * lean + 1.7 * look),
            -88.9 + 0.016 * lean * lean + settle(0.095) + nod * compression(0.14),
        );
        let feet = [-1., 1.].map(|sign| self.foot(t, sign * lead, lead));
        let arms = [-1., 1.].map(|sign| self.gesture(t - 0.12 * seed.sin(), sign * lead, seed));
        Pose {
            hip,
            chest,
            head,
            tilt: lead * tilt,
            turn: lead * turn,
            look: lead * look,
            glide: [0.; 2],
            shoe_yaw: 0.,
            measured: 0.,
            knee_offset: [0.; 2],
            feet,
            arms,
        }
    }

    fn foot(self, t: f32, side: f32, lead: f32) -> Foot {
        let other = side < 0.;
        let beat = if other { t + 1. } else { t };
        let bar = if other { t + 2. } else { t };
        // A step starts and ends at the same planted heel. Displacement
        // is only possible between liftoff and landing. Pitch rolls the
        // shoe onto its toe on a touch, with no translation of the stance leg.
        let (phase, movement) = match self {
            StepTouch => (
                bar * 0.5,
                [[-5., 4., 0.27], [-10.5, 1.3, 0.28], [-5., 4.5, 0.32]],
            ),
            // Tuck the free knee, brush diagonally across and open back
            // out. Follow with the same footwork on the opposite leg.
            Shuffle if t.rem_euclid(4.) < 2. => {
                (beat, [[-3., 6., 0.34], [-7., 9., 0.55], [-4., 3., 0.26]])
            }
            Shuffle => (beat, [[-5., 5., 0.29], [-12., 3.2, 0.4], [-6., 4.2, 0.3]]),
            ClubStep => (
                bar * 0.5,
                [[-2., 2.1, 0.2], [-6.5, 1.2, 0.28], [-4., 2.2, 0.26]],
            ),
            TwoStep => (beat, [[-2., 3., 0.22], [-4., 4.5, 0.38], [-2., 2.8, 0.24]]),
            ToeTouch => (
                bar * 0.5,
                [[3., 2.9, 0.18], [7., 1.4, 0.32], [3., 2.6, 0.22]],
            ),
            Skate => (
                bar * 0.5,
                [[3., 3., 0.23], [-5., 7., 0.56], [-8., 3.4, 0.42]],
            ),
            CrossStep => (
                bar * 0.5,
                [[-7., 7., 0.28], [-14., 1.4, 0.33], [-9., 7.4, 0.27]],
            ),
            SideRock => (
                bar * 0.5,
                [[-1., 2.4, 0.28], [-4.3, 5., 0.58], [-3., 1.6, 0.24]],
            ),
            // Brush in behind the other ankle and release close to the floor.
            Gather => (
                bar * 0.5,
                [[-6., 2.6, 0.24], [-12., 3.8, 0.54], [-10., 2., 0.39]],
            ),
            Pump => (beat, [[-2., 1.7, 0.26], [-3., 4.5, 0.48], [-1., 2., 0.31]]),
            // Both taps use the same free foot. The second accent opens out.
            DoubleTap if bar.rem_euclid(4.) >= 3. => (
                1. + bar.rem_euclid(1.),
                [[1., 5., 0.27], [5., 3., -0.23], [3., 4., 0.11]],
            ),
            DoubleTap if bar.rem_euclid(4.) >= 2. => (
                1. + bar.rem_euclid(1.),
                [[-4., 3., 0.19], [-8., 4.7, 0.42], [-6., 2.9, 0.31]],
            ),
            DoubleTap | Reach | Pull | Point | Roll | Jack | Wave | Clap | Sway | Bounce
            | HipSway | Lift | Shimmy => (0., [[0.; 3]; 3]),
        };
        // Leave a short double-support interval around each transfer.
        let phase = 1. + ((phase.rem_euclid(2.) - 1.1) / 0.8).clamp(0., 1.);
        let [reach, lift, pitch] = if phase <= 1. {
            [0.; 3]
        } else {
            let [a, b, c] = movement;
            cycle(
                phase,
                2.,
                &[[0.; 3], [0.; 3], [0.; 3], [0.; 3], [0.; 3], a, b, c],
            )
        };
        Foot {
            ankle: vec2(side * lead * (STANCE + reach), -3.1 - lift),
            pitch,
        }
    }

    fn gesture(self, t: f32, side: f32, seed: f32) -> Arm {
        let lead = side > 0.;
        let beat = if lead { t } else { t + 1. };
        let drift = (t * PI * 0.5 + seed).sin() * side;
        let (swing, back) = (beat * PI).sin_cos();
        let sweep = (t * PI * 0.5).sin() * side;
        // Shoulder and forearm angles from the downward vertical, then
        // foreshortening. Keep the arms low between the occasional reaches.
        let [upper, lower, projection] = match self {
            // Long diagonal reach, sweep across the waist and back up.
            // Keep the other hand at the hip with the elbow turned out.
            Point if lead => cycle(
                t,
                4.,
                &[
                    [2.50, 2.52, 1.],
                    [2.32, 2.27, 1.],
                    [1.68, 1.48, 0.94],
                    [0.83, -0.13, 0.87],
                    [0.43, -1.01, 1.],
                    [0.52, -0.66, 0.94],
                    [0.88, 0.41, 0.89],
                    [1.83, 1.89, 0.98],
                ],
            ),
            Point => [0.72, -0.72, 0.96],
            // Alternating forearm circles with a small shoulder lead.
            Roll => [0.53 + 0.18 * back, 1.64 + 0.51 * swing, 0.78 + 0.12 * back],
            // Low scissoring sweeps, a loose elbow on the crossing step,
            // then a low arm swing as the trailing foot brushes in.
            Skate => [
                0.49 - 0.31 * sweep,
                0.11 - 0.84 * sweep,
                0.87 + 0.11 * drift,
            ],
            CrossStep => [0.36 + 0.19 * back, 0.66 + 0.56 * sweep, 0.77 - 0.1 * back],
            Shuffle => [0.43 + 0.23 * swing, 0.72 + 0.64 * swing, 0.81 + 0.1 * back],
            // Elbows stay in while the wrists answer the small foot taps.
            ClubStep => [
                0.2 + 0.09 * sweep,
                1.41 + 0.34 * sweep + 0.19 * back,
                0.72 + 0.06 * drift,
            ],
            Gather => [0.46 + 0.25 * sweep, 0.21 + 0.91 * sweep, 0.84 + 0.1 * drift],
            ToeTouch => [0.38 - 0.19 * sweep, 1.04 - 0.63 * sweep, 0.81 + 0.09 * back],
            Shimmy => [0.59 + 0.12 * back, 1.86 + 0.23 * swing, 0.84 + 0.12 * back],
            SideRock if lead => [0.56 + 0.18 * sweep, 1.79 + 0.39 * sweep, 0.8 + 0.09 * back],
            SideRock => [0.49 + 0.28 * sweep, 0.36 + 0.91 * sweep, 0.8 + 0.1 * swing],
            HipSway if lead => [0.62, -0.67, 0.94],
            HipSway => [0.32 + 0.14 * sweep, 0.24 + 0.4 * sweep, 0.93],
            DoubleTap => [
                0.68 + 0.32 * sweep,
                1.13 + 0.44 * sweep + 0.21 * swing,
                0.82 + 0.1 * back,
            ],
            // Draw both elbows back on the downbeat, release on the upbeat.
            Bounce => [
                0.45 + 0.14 * sweep,
                1.05 + 0.42 * (TAU * (t - 0.1)).cos(),
                0.75,
            ],
            // One short punch above the shoulder, then a smaller answer.
            Pump if lead => cycle(
                t,
                2.,
                &[
                    [2.78, 2.92, 1.],
                    [2.46, 2.96, 0.99],
                    [1.84, 3.08, 0.9],
                    [1.94, 3.05, 0.94],
                    [2.32, 2.92, 1.],
                    [1.93, 2.99, 0.95],
                    [1.62, 3.08, 0.87],
                    [2.19, 3.01, 0.95],
                ],
            ),
            Pump => [0.62 + 0.21 * swing, 0.21 + 0.61 * back, 0.84],
            // A long two-handed release with a soft hold above the head.
            Lift => cycle(
                t - 0.22 * side,
                8.,
                &[
                    [0.5, 0.82, 0.81],
                    [0.83, 1.75, 0.83],
                    [1.46, 2.73, 0.91],
                    [2.2, 2.78, 0.99],
                    [2.77, 2.84, 1.],
                    [2.59, 2.66, 1.],
                    [2.68, 3.05, 1.],
                    [1.62, 2.47, 0.92],
                ],
            ),
            // Send one palm diagonally out, then let the elbow lead it back.
            Reach => cycle(
                t + if lead { 0. } else { 2. },
                4.,
                &[
                    [0.56, 1.52, 0.84],
                    [1.01, 1.72, 0.93],
                    [1.97, 2.08, 1.],
                    [1.46, 2.13, 0.92],
                    [0.63, 1.64, 0.81],
                    [0.4, 0.71, 0.81],
                    [0.34, 0.28, 0.86],
                    [0.39, 0.84, 0.79],
                ],
            ),
            Pull => [0.49 + 0.23 * sweep, 0.93 + 0.81 * sweep, 0.8 - 0.11 * sweep],
            Clap => cycle(
                t - 1.,
                2.,
                &[
                    [2.95, 3.75, 1.],
                    [2.65, 3.52, 1.],
                    [2.27, 3.15, 0.99],
                    [2.04, 3.04, 1.],
                    [1.87, 2.88, 1.],
                    [1.94, 2.94, 1.],
                    [2.26, 3.11, 1.],
                    [2.69, 3.35, 1.],
                ],
            ),
            Wave if lead || seed.cos() > 0.48 => cycle(
                t - 0.15 * side,
                4.,
                &[
                    [2.91, 3.16, 1.],
                    [2.43, 2.94, 1.],
                    [2.04, 2.62, 0.97],
                    [2.27, 3.37, 0.98],
                    [2.77, 3.69, 1.],
                    [2.56, 3.82, 1.],
                    [1.96, 3.65, 0.93],
                    [2.24, 3.09, 0.96],
                ],
            ),
            Jack if lead => cycle(
                t - 0.04,
                2.,
                &[
                    [2.79, 3.05, 1.],
                    [2.47, 3.04, 1.],
                    [1.62, 3.07, 0.93],
                    [1.12, 2.92, 0.92],
                    [1.22, 2.6, 0.94],
                    [1.13, 2.46, 0.96],
                    [1.38, 2.92, 1.],
                    [2.34, 3.17, 1.],
                ],
            ),
            StepTouch => [0.4 - 0.21 * sweep, 0.3 - 0.72 * sweep, 0.85 + 0.1 * back],
            TwoStep => cycle(
                beat - 0.12,
                2.,
                &[
                    [0.67, -0.32, 0.77],
                    [0.64, -0.58, 0.78],
                    [0.42, -0.63, 0.74],
                    [0.22, -0.42, 0.68],
                    [0.14, 0.16, 0.82],
                    [0.36, 0.74, 0.92],
                    [0.61, 1.42, 0.76],
                    [0.76, 0.56, 0.72],
                ],
            ),
            Sway if lead && seed.cos() < -0.35 => cycle(
                t + seed,
                4.,
                &[
                    [0.17, 0.71, 0.8],
                    [0.44, 1.69, 0.7],
                    [0.81, 2.56, 0.91],
                    [0.77, 2.15, 0.78],
                    [0.43, 1.34, 0.73],
                    [0.30, 1.01, 0.82],
                    [0.25, 1.39, 0.7],
                    [0.23, 1.12, 0.79],
                ],
            ),
            Sway if lead && seed.sin() > 0. => [0.26 + 0.16 * drift, 1.64 + 0.41 * drift, 0.67],
            _ if seed.cos() > 0. => [0.48 + 0.08 * drift, -0.66 + 0.13 * drift, 0.92],
            _ => [0.19 + 0.10 * drift, 0.24 + 0.39 * drift, 0.91],
        };
        Arm {
            projected: None,
            upper,
            lower,
            projection,
            point: f32::from(self == Point && lead),
            open: match self {
                Lift | Reach | Wave | Clap => ease((upper - 0.7) / 0.95),
                Bounce | Skate => 0.7,
                Pump | Jack | Point if lead => 0.,
                _ => 0.38 + 0.28 * drift,
            },
            wrist: match self {
                Lift | Wave | SideRock => 0.31 * swing + 0.13 * drift,
                Shimmy | Roll => 0.35 * back,
                Bounce => -0.12 * sweep,
                _ => 0.,
            },
        }
    }
}

impl Pose {
    // Reconstruct the shuffle in the plane of travel. In the frontal
    // recording, a passing leg often hides the other ankle entirely.
    #[cfg(test)]
    fn shuffle(&mut self, t: f32, lead: f32, kick: f32) {
        // Turn into the running man, face front for crossed steps, then
        // take the last run on the other diagonal.
        let [yaw, stride, height] = cycle(
            t,
            32.,
            &[
                [0.35, 10., 10.],
                [0.82, 15., 13.],
                [0.55, 12., 11.],
                [0., 8., 7.],
                [-0.38, 9., 8.],
                [-0.84, 15., 13.],
                [-0.9, 16., 14.],
                [-0.7, 14., 12.],
                [-0.24, 10., 11.],
                [0., 8., 8.],
                [0.18, 9., 10.],
                [0.66, 14., 13.],
                [0.86, 15., 14.],
                [0.6, 12., 11.],
                [0., 8., 7.],
                [-0.24, 9., 9.],
            ],
        );
        let facing = lead * yaw;
        let weight = lead * (PI * t).sin();
        let forward = facing.abs();
        let landing = (PI * t).cos().powi(2);
        let rise = 4.2 * landing + kick * 0.8;
        let lean = 3.8 * facing + 0.25 * (self.chest.x - self.hip.x);
        self.hip = vec2(weight * (6.4 - 3.6 * forward), -47.4 + rise);
        self.chest = self.hip + vec2(lean, -28.8 - 0.65 * (TAU * t).sin());
        self.head = self.chest + vec2(2.4 * facing, -11.8 - 0.38 * (TAU * t - 0.35).sin());
        self.turn = 0.8 * facing - 0.13 * weight;
        self.tilt = 1.6 * weight;
        self.look = 0.9 * facing;
        self.shoe_yaw = facing;
        for (i, side) in [-1., 1.].into_iter().enumerate() {
            let phase = (t + f32::from(side * lead < 0.)).rem_euclid(2.);
            // Land ahead, draw the supporting foot back in two pulses,
            // recover the heel under the knee and unfold before contact.
            let [travel, lift, pitch] = cycle(
                phase,
                2.,
                &[
                    [1., 0., 0.],
                    [0.54, 0., 0.],
                    [0., 0., 0.],
                    [-0.41, 0., 0.],
                    [-1., 0., 0.],
                    [-0.85, 0.54, 0.38],
                    [0.08, 1., 0.58],
                    [0.69, 0.49, 0.15],
                ],
            );
            let lane = 8.4 - 7. * forward;
            // On front-facing counts alternate a cross with a kick out.
            let crossing = -(PI * 0.5 * t).cos();
            let cross = (1. - ease(forward / 0.55)) * lift * (0.25 + crossing);
            let x = side * (lane - 13. * cross) + facing * stride * travel;
            self.glide[i] = x - side * STANCE;
            self.feet[i] = Foot {
                ankle: vec2(side * STANCE, -3.1 - height * lift),
                pitch,
            };
            // Drive the knee forward while the heel is still behind.
            self.knee_offset[i] = facing * (2.2 + 12. * lift) + side * (1.4 - 1.6 * cross);
            // Let the opposite arm lead the knee, retaining the accents
            // of the filmed wrists instead of replaying their tracking noise.
            let swing = (PI * (phase + 0.08)).sin();
            let drive = side * facing;
            let reach = 0.5 + 0.5 * swing;
            let arm = Arm {
                upper: 0.46 + 0.31 * drive * swing,
                lower: (1.1 + 0.52 * swing) * (1. - forward) + drive * (0.68 + 1.54 * reach),
                projection: 0.82 + 0.08 * swing,
                open: 0.3,
                ..Default::default()
            };
            self.arms[i] = arm.blend(self.arms[i], 0.34 + 0.16 * (1. - forward));
        }
        self.measured = 1.;
    }
}

// A tracked phrase is a single performance. The source clock is mapped to
// 32 counts and never restarted when a hand or foot changes direction.
#[derive(Clone, Copy, Debug)]
#[cfg(test)]
pub(super) enum Performance {
    Club,
    Shuffle,
    Stage,
    Cross,
}

#[cfg(test)]
impl Performance {
    pub(super) fn pose(self, t: f32, lead: f32, seed: f32, kick: f32) -> Pose {
        use super::tracks;
        let keys = match self {
            Self::Club => &tracks::CLUB,
            Self::Shuffle => &tracks::SHUFFLE,
            Self::Stage => &tracks::STAGE,
            Self::Cross => &tracks::CROSS,
        };
        let frame = t.rem_euclid(32.) * 4.;
        let i = frame.floor() as usize % keys.len();
        let a = keys[i];
        let b = keys[(i + 1).min(keys.len() - 1)];
        let value = |k: usize| lerp(f32::from(a[k])..=f32::from(b[k]), frame.fract()) * 0.01;
        // A short neutral transfer at either end closes the loop without
        // forcing the last captured stance to jump straight to the first.
        let phase = t.rem_euclid(32.);
        let mix = ease(phase.min(32. - phase) / 1.5);
        let mut pose = Move::ClubStep.pose(phase, lead, seed, kick);
        let rest = pose;
        let stage = matches!(self, Self::Stage);
        let shuffle = matches!(self, Self::Shuffle);
        if !stage && !shuffle {
            pose.hip = vec2(lead * value(0), -48. + value(1) + kick);
        }
        let lean = lead * value(2);
        pose.chest = pose.hip + vec2(lean, -29. + 0.016 * lean * lean);
        pose.turn = lead * value(3);
        pose.tilt = lead * value(4);
        pose.look = lead * value(5) * 0.2;
        pose.head = pose.chest + vec2(lead * value(5), -11.9);
        for (index, side) in [-1., 1.].into_iter().enumerate() {
            // Upper arm, forearm, projected reach, ankle offset, lift and
            // knee displacement. Mirror the whole chain for left leads.
            let k = if side * lead < 0. { 6 } else { 12 };
            pose.arms[index] = Arm {
                upper: value(k),
                lower: value(k + 1),
                projection: value(k + 2),
                open: 0.42,
                ..Default::default()
            };
            // The stage shot cuts off the shoes. Keep the low club step.
            if !stage && !shuffle {
                let lift = (value(k + 4) - value(if k == 6 { 16 } else { 10 })).max(0.);
                let free = ease(lift / 2.7);
                pose.feet[index] = Foot {
                    ankle: vec2(
                        lerp(side * STANCE..=side * (value(k + 3) - STANCE), free),
                        -3.1 - lift,
                    ),
                    pitch: 0.46 * free,
                };
                let bend = value(k + 5);
                // The club camera sees the knees in perspective. Once
                // projected front-on, keep each knee tracking its own toes.
                pose.knee_offset[index] = side
                    * if matches!(self, Self::Cross) {
                        (1.5 + 0.25 * bend).clamp(0.5, 2.5)
                    } else {
                        bend
                    };
            }
        }
        if shuffle {
            pose.shuffle(phase, lead, kick);
        } else {
            pose.measured = if stage { 0. } else { 1. };
        }
        rest.blend(pose, mix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffle_draws_the_support_back_as_the_other_knee_rises() {
        for lead in [-1., 1.] {
            for (beat, direction) in [(2., lead), (12., -lead), (24., lead)] {
                for step in [0., 1.] {
                    let support = if step == 0. { lead } else { -lead };
                    let mut last = f32::INFINITY;
                    for i in 0..=20 {
                        let mut p =
                            Performance::Shuffle.pose(beat + step + i as f32 / 20., lead, 0., 0.);
                        p.ground();
                        let ankle = p.leg(support).2;
                        assert!((ankle.y + 3.1).abs() < 0.001);
                        assert!(ankle.x * direction <= last + 0.001);
                        last = ankle.x * direction;
                        if i == 10 {
                            let (hip, knee, shoe, _) = p.leg(-support);
                            assert!((knee.x - hip.x) * direction > 7.);
                            assert!(shoe.y < -14.);
                            assert!((ankle.x - p.hip.x).abs() < 3.);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn shuffle_transfers_keep_ankles_and_knees_continuous() {
        for lead in [-1., 1.] {
            for side in [-1., 1.] {
                let leg = |t: f32| {
                    let mut p = Performance::Shuffle.pose(t, lead, 0., 0.);
                    p.ground();
                    p.leg(side)
                };
                let mut last = leg(0.);
                let mut peak = (0., 0.);
                let mut crossing = 0_f32;
                for i in 1..=32 * 120 {
                    let t = i as f32 / 120.;
                    let next = leg(t);
                    let speed = (next.2 - last.2).length().max((next.1 - last.1).length()) * 120.;
                    if speed > peak.0 {
                        peak = (speed, t);
                    }
                    crossing = crossing.max(-side * next.2.x);
                    last = next;
                }
                assert!(peak.0 < 95., "peak speed and beat: {peak:?}");
                assert!(crossing > 2., "lost crossing: {crossing}");
            }
        }
    }

    #[test]
    fn club_knees_follow_the_line_from_hip_to_shoe() {
        for lead in [-1., 1.] {
            for i in 6..=122 {
                let mut p = Performance::Cross.pose(i as f32 / 4., lead, 0., 0.);
                p.ground();
                for side in [-1., 1.] {
                    let (hip, knee, ankle, _) = p.leg(side);
                    assert!(
                        side * (knee.x - (hip.x + ankle.x) * 0.5) >= -0.001,
                        "beat {}",
                        i as f32 / 4.
                    );
                }
            }
        }
    }

    #[test]
    fn captured_phrases_hold_support_and_close_on_the_same_pose() {
        use Performance::*;
        for track in [Club, Shuffle, Stage, Cross] {
            for lead in [-1., 1.] {
                let pose = |time| {
                    let mut p = track.pose(time, lead, 0., 0.);
                    p.ground();
                    p
                };
                let mut last = pose(0.);
                for i in 1..=32 * 60 {
                    let p = pose(i as f32 / 60.);
                    let mut support = false;
                    for side in [-1., 1.] {
                        let (hip, knee, ankle, _) = p.leg(side);
                        assert!((knee - hip).length() <= 24.01 && (knee - ankle).length() <= 24.01);
                        support |= (ankle.y + 3.1).abs() < 0.0001;
                        let speed = (p.arm(false, side).2 - last.arm(false, side).2).length() * 60.;
                        assert!(speed < 150., "{track:?} frame {i} speed {speed}");
                    }
                    assert!(support);
                    last = p;
                }
                assert_eq!(pose(0.).head, last.head);
            }
        }
    }

    #[test]
    fn weight_follows_the_support_leg_through_each_step() {
        for step in [
            StepTouch, Shuffle, ClubStep, TwoStep, ToeTouch, Skate, CrossStep, SideRock, Gather,
            Pump, DoubleTap,
        ] {
            for lead in [-1., 1.] {
                for frame in 0..160 {
                    let mut pose = step.pose(frame as f32 / 40., lead, 0., 0.);
                    pose.ground();
                    for side in [-1., 1.] {
                        if pose.leg(side).2.y < -3.2 {
                            assert!(pose.hip.x * side < 0., "{step:?} frame {frame}");
                            assert_eq!(pose.leg(-side).2, vec2(-side * STANCE, -3.1));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cross_steps_and_double_taps_have_distinct_free_foot_paths() {
        for lead in [-1., 1.] {
            let ankle = |step: Move, t, sign| {
                let mut pose = step.pose(t, lead, 0., 0.);
                pose.ground();
                pose.leg(sign).2
            };
            let home = ankle(CrossStep, 0., -lead);
            assert!(ankle(CrossStep, 1., -lead).x * lead > 3.);
            assert_eq!(ankle(CrossStep, 2., -lead), home);
            assert!(ankle(DoubleTap, 0.5, -lead).x * lead > home.x * lead + 7.);
            assert_eq!(ankle(DoubleTap, 1., -lead), home);
            assert!(ankle(DoubleTap, 1.5, -lead).x * lead < home.x * lead - 4.);
            assert_eq!(ankle(DoubleTap, 2., -lead), home);
            for step in [DoubleTap, CrossStep, Skate, SideRock] {
                for i in 0..=80 {
                    assert_eq!(ankle(step, i as f32 / 40., lead), vec2(-home.x, home.y));
                }
            }
        }
    }

    #[test]
    fn side_touches_and_brushes_stay_low_and_move_in_opposite_directions() {
        for lead in [-1., 1.] {
            let toe = ToeTouch.pose(1., lead, 0., 0.).leg(-lead).2;
            let brush = Gather.pose(1., lead, 0., 0.).leg(-lead).2;
            assert!(toe.x * lead < -STANCE - 5. && toe.y > -5.);
            assert!(brush.x * lead > 0. && brush.y > -8.);
            for i in 0..80 {
                let t = i as f32 / 20.;
                for step in [Bounce, HipSway, Pull] {
                    let pose = step.pose(t, lead, 0., 1.);
                    assert!(pose.hip.y < -40.);
                    for side in [-1., 1.] {
                        assert_eq!(pose.leg(side).2, vec2(side * STANCE, -3.1));
                    }
                }
            }
        }
        let high = Lift.pose(4., 1., 0., 0.);
        for side in [-1., 1.] {
            assert!(high.arm(false, side).2.y < high.head.y - 10.);
            assert_eq!(high.open_hand(side), 1.);
        }
    }

    #[test]
    fn planted_shoes_stay_fixed_in_world_space_on_each_travelling_step() {
        use super::super::cast::{Cast, STRIDES};
        let cast = Cast::default();
        for (row, distance) in [(0, 116.), (1, 68.)] {
            for column in 0..2 {
                let mut previous = [None::<f32>; 2];
                for i in 0..=170 * 32 {
                    let beat = i as f32 / 32.;
                    let (from, Some(pair)) = cast.place(row, column, beat) else {
                        continue;
                    };
                    let base = (from as f32 + pair.toward * pair.progress()) * distance;
                    let mut pose = Move::side_step(beat, pair.toward, 0.2, 0.);
                    if let Some(t) = pair.travel() {
                        pose.travel(t, pair.toward * distance / STRIDES);
                    }
                    for (last, sign) in previous.iter_mut().zip([-1., 1.]) {
                        let (thigh, knee, ankle, _) = pose.leg(sign);
                        assert!((knee - thigh).length() < 24.01 && (knee - ankle).length() < 24.01);
                        let planted = (ankle.y + 3.1).abs() < 0.0001;
                        if let Some(x) = *last
                            && planted
                        {
                            assert!((base + ankle.x - x).abs() < 0.001);
                        }
                        *last = planted.then_some(base + ankle.x);
                    }
                    assert!(previous.iter().any(Option::is_some));
                }
            }
        }
    }

    #[test]
    fn only_a_fast_arm_is_limited_and_it_recovers_full_reach() {
        for fps in [24., 30., 60., 120.] {
            let dt = 1. / fps;
            let mut pose = Point.pose(2., 1., 0., 1.);
            let mut history = pose.arms;
            let target = Point.pose(0., 1., 0., 1.);
            pose = target;
            pose.arms[0].upper += 0.01;
            let small = pose.arms[0].upper;
            let before = history[1];
            pose.limit_arms(Some(dt), &mut history);
            assert_eq!(pose.arms[0].upper, small);
            assert!((pose.arms[1].upper - before.upper).abs() <= 5.61 * dt);
            assert!((pose.arms[1].lower - before.lower).abs() <= 8.21 * dt);
            assert_eq!(pose.hip, target.hip);
            for _ in 0..fps as usize {
                pose = target;
                pose.limit_arms(Some(dt), &mut history);
            }
            assert_eq!(pose.arm(false, 1.).2, target.arm(false, 1.).2);
        }
    }

    #[test]
    fn diagonal_reaches_alternate_while_the_other_hand_stays_low() {
        for (t, side) in [(1., 1.), (3., -1.)] {
            let pose = Reach.pose(t, 1., 0., 0.);
            let wrist = pose.arm(false, side).2;
            assert!((wrist.x - pose.chest.x) * side > 32.);
            assert!(wrist.y < pose.chest.y - 7.);
            assert!(pose.arm(false, -side).2.y > pose.chest.y + 22.);
        }
    }

    #[test]
    fn disco_reach_alternates_between_the_sky_and_opposite_hip() {
        for lead in [-1., 1.] {
            let high = Point.pose(0., lead, 0., 0.);
            let low = Point.pose(2., lead, 0., 0.);
            let (_, _, wrist, hand) = high.arm(false, lead);
            assert!(hand.x * lead > 0.4 && hand.y < -0.5);
            assert!(wrist.y < high.head.y && high.pointing(lead) == 1.);
            let (shoulder, elbow, wrist, hand) = low.arm(false, lead);
            // Retain a visible elbow when the hand crosses the silhouette.
            assert!((elbow.x - shoulder.x) * lead > 5.);
            assert!((wrist.y + hand.y * 6. - low.hip.y).abs() < 4.);
            assert!((wrist.x + hand.x * 6. - low.hip.x) * lead < 0.);
            assert_eq!(low.pointing(-lead), 0.);
            for side in [-1., 1.] {
                assert_eq!(high.leg(side).2, low.leg(side).2);
            }
        }
    }

    #[test]
    fn lateral_steps_have_a_stationary_support_and_a_returning_foot() {
        let support = StepTouch.foot(0., 1., 1.).ankle;
        for i in 0..=60 {
            let time = i as f32 / 30.;
            assert_eq!(StepTouch.foot(time, 1., 1.).ankle, support);
        }
        let start = StepTouch.foot(0., -1., 1.).ankle;
        assert!(StepTouch.foot(1., -1., 1.).ankle.x > start.x + 10.);
        assert_eq!(StepTouch.foot(2., -1., 1.).ankle, start);
    }
}
