//! Original beat-keyed poses for the silhouettes. Coordinates are in hundredths
//! of standing height. The feet share a stance across all dance phrases.
use super::ease;
use super::roster::Rhythm;
use eframe::egui::{Vec2, lerp, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Move {
    Point,
    Roll,
    StepTouch,
    Open,
    Jack,
    HeelTap,
    TwoStep,
    Shoulder,
    Wave,
    Clap,
    Sway,
    Skate,
    SideRock,
    Flick,
    Dip,
    Shimmy,
    DoubleTap,
    BodyRoll,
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
    feet: [Foot; 2],
    arms: [Arm; 2],
}

impl Arm {
    fn blend(self, next: Self, t: f32) -> Self {
        Self {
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

    pub(super) fn blend(self, next: Self, t: f32) -> Self {
        let mix = |a, b| lerp(a..=b, t);
        Self {
            hip: lerp(self.hip..=next.hip, t),
            chest: lerp(self.chest..=next.chest, t),
            head: lerp(self.head..=next.head, t),
            tilt: mix(self.tilt, next.tilt),
            turn: mix(self.turn, next.turn),
            look: mix(self.look, next.look),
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
        let turnout = 0.22 * sign * (1. - self.turn.abs()) + 0.91 * self.turn;
        let knee = (thigh + ankle) * 0.5 + axis.normalized().rot90() * bend * turnout;
        // The torso can twist while the grounded shoe keeps its orientation.
        let foot = vec2(sign * pitch.cos(), pitch.sin());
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
        let dir = |a: f32| down * a.cos() + outward * a.sin();
        let flexion = (arm.lower - elevation).clamp(-1.45, 2.1);
        let elbow = socket + dir(elevation) * 16.2;
        let wrist = elbow + dir(elevation + flexion) * (14.4 * arm.projection);
        let hand = dir(elevation + 0.86 * flexion + arm.wrist);
        (socket, elbow, wrist, hand)
    }

    // Blend in body space first. Lock the lower sole, then bring the pelvis
    // within reach of both ankles without ever sliding the supporting shoe.
    pub(super) fn ground(&mut self) {
        let floor = self.feet[0].ankle.y.max(self.feet[1].ankle.y);
        for (foot, sign) in self.feet.iter_mut().zip([-1., 1.]) {
            foot.ankle.y += -3.1 - floor;
            let free = ease((-3.1 - foot.ankle.y) / 1.1);
            // The free foot can cross the centre line. Its anatomical side
            // still determines the heel it must return to.
            foot.ankle.x = lerp(sign * STANCE..=foot.ankle.x, free);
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

const STANCE: f32 = 12.5;

impl Move {
    pub(super) fn side_step(t: f32, toward: f32, seed: f32, kick: f32) -> Pose {
        let mut step = TwoStep.pose(t + 0.8, toward, seed, kick);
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
        let [weight] = cycle(
            t,
            2.,
            &[
                [0.62],
                [1.],
                [0.77],
                [0.09],
                [-0.62],
                [-1.],
                [-0.77],
                [-0.09],
            ],
        );
        let [slow] = cycle(
            t,
            4.,
            &[
                [0.65],
                [1.],
                [0.91],
                [0.26],
                [-0.65],
                [-1.],
                [-0.91],
                [-0.26],
            ],
        );
        let [lag] = cycle(t - 0.16, 2., &[[0.82], [0.94], [-0.82], [-0.94]]);
        let roll = (t * PI * 0.5 + seed).sin();
        let (swing, back) = (t * PI).sin_cos();
        let [sit] = cycle(
            t,
            4.,
            &[[0.], [0.1], [0.75], [1.], [0.86], [0.24], [0.], [0.]],
        );
        // Hip offset, rebound, lean from the waist, shoulder slope and yaw.
        let (shift, bounce, lean, tilt, turn) = match self {
            // Counterbalance the overhead reach with the opposite hip.
            Point => (-9.1 * slow, 4.9, 5.2 * slow, -3. * slow, 0.31 * slow),
            Roll => (8.3 * weight, 5.7, -4.4 * lag, 3. * lag, 0.39 * slow),
            StepTouch => (
                9.7 * slow,
                5.7,
                4.1 * lag - 2. * slow,
                3.8 * slow,
                0.4 * slow,
            ),
            // Gather on one side, lift a knee and open into the next landing.
            Open => (
                9. * weight,
                6.6,
                -4.8 * lag + 2.2 * roll,
                3.8 * weight,
                -0.43 * lag,
            ),
            TwoStep => (9.6 * weight, 5.8, -5.2 * lag, 3.5 * weight, 0.28 * lag),
            Jack => (
                5.6 * slow,
                7.3,
                2.8 * roll + 3.6 * impact,
                3.1 * lag,
                0.33 + 0.19 * slow,
            ),
            HeelTap => (8.7 * weight, 5.7, 3.5 * lag, 3.1 * weight, -0.21 * weight),
            Shoulder => (8.1 * weight, 5.1, -7.5 * lag, 3.8 * lag, -0.34 * lag),
            Clap => (7.5 * weight, 5.6, 2.7 * slow, 0.6 * lag, 0.06 * slow),
            Wave => (7.7 * slow, 6.1, 6.4 * roll, 3.9 * roll, 0.30 * roll),
            // Stay low on the glide, then gather the trailing foot. In the
            // cross step the torso unwinds against the passing leg instead.
            Skate => (
                11.4 * slow,
                4.1,
                5.8 * slow - 2. * lag,
                -3.2 * slow,
                0.46 * slow,
            ),
            CrossStep => (9.5 * slow, 5.0, -4.8 * slow, 3.6 * lag, -0.55 * slow),
            SideRock => (8.5 * slow, 3.8, 4.9 * roll, -3.5 * lag, 0.66 * slow),
            Flick => (
                8.6 * weight,
                6.4,
                3.4 + 2.3 * lag,
                -3.6 * lag,
                0.55 + 0.18 * lag,
            ),
            // A long sit over four beats versus a ripple from ribs to hips.
            Dip => (
                5.4 * slow - 3. * sit,
                3.1,
                10. * sit - 2.5,
                2.4 * lag,
                0.63 + 0.14 * slow,
            ),
            BodyRoll => (
                4.4 * slow - 3.8 * swing,
                2.8,
                7.5 * back,
                2.5 * slow,
                0.56 + 0.19 * roll,
            ),
            Shimmy => (6.2 * slow, 3.1, -3. * lag, 4. * back, -0.52 * swing),
            DoubleTap => (9.9 * slow, 4.8, -3.8 * lag, 3.2 * slow, 0.38 * slow),
            Lift => (5.2 * slow, 4.3, 3. * roll, -1.6 * slow, 0.23 * roll),
            Pump => (7.4 * weight, 6.2, -3.5 * lag, -3.9 * lag, -0.36 * weight),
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
                Dip => 10. * sit,
                Skate => 4.4 * slow.abs(),
                BodyRoll => 3. * (1. - (PI * (t + 3. * lag)).cos()),
                _ => 0.,
            };
            level + depth * (0.78 * compression(lag) + 0.66 * kick)
        };
        let hip = vec2(lead * shift, -48. + settle(0.));
        let chest = vec2(
            hip.x + lead * lean,
            -77. + 0.016 * lean * lean + settle(0.055) + 0.8 * impact,
        );
        let nod = match self {
            Jack | Pump => 3.2,
            Sway => 0.45,
            _ => 1.5,
        };
        // Spot the next direction before the shoulders arrive. Smaller
        // head movements on the shimmy let the shoulders move independently.
        let look = match self {
            SideRock | CrossStep | Skate => (PI * 0.5 * (t + 0.84)).sin(),
            Dip | BodyRoll | Flick => 0.8 + 0.2 * roll,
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
            Open => (beat, [[1.8, 5.6, 0.28], [4.4, 11.3, 0.62], [3., 5., 0.46]]),
            TwoStep => (beat, [[-2., 5., 0.28], [-6., 8., 0.58], [-3., 4.8, 0.35]]),
            Shoulder => (beat, [[1., 4., 0.41], [2., 7., 0.52], [1., 3., 0.27]]),
            HeelTap => (beat, [[3., 5., 0.25], [6., 1.4, 0.31], [3., 4., 0.23]]),
            Skate => (
                bar * 0.5,
                [[3., 3., 0.23], [-5., 7., 0.56], [-11., 4.3, 0.48]],
            ),
            CrossStep => (
                bar * 0.5,
                [[-7., 7., 0.28], [-16., 3.4, 0.42], [-9., 7.4, 0.27]],
            ),
            SideRock => (
                bar * 0.5,
                [[-1., 2.4, 0.28], [-4.3, 5., 0.58], [-3., 1.6, 0.24]],
            ),
            Flick => (beat, [[2., 4.8, 0.33], [5., 14.6, 0.92], [-1., 7.6, 0.62]]),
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
            DoubleTap | Point | Roll | Jack | Wave | Clap | Sway | Dip | BodyRoll | Lift
            | Shimmy => (0., [[0.; 3]; 3]),
        };
        let phase = phase.rem_euclid(2.);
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
            Roll => [0.92 + 0.29 * back, 1.98 + 0.79 * swing, 0.78 + 0.13 * back],
            // Low scissoring sweeps, a loose elbow on the crossing step,
            // then alternating compact pulls on a high heel recovery.
            Skate => [
                0.68 - 0.48 * sweep,
                0.28 - 1.14 * sweep,
                0.87 + 0.11 * drift,
            ],
            CrossStep => [0.36 + 0.19 * back, 1.86 + 0.73 * swing, 0.77 - 0.1 * back],
            Flick => [0.71 - 0.44 * swing, 1.48 - 1.18 * swing, 0.81 - 0.11 * back],
            Shimmy => [0.87 + 0.25 * back, 2.14 + 0.48 * swing, 0.84 + 0.12 * back],
            SideRock if lead => [0.78 + 0.32 * sweep, 2.71 + 0.52 * sweep, 0.8 + 0.09 * back],
            SideRock => [0.49 + 0.28 * sweep, 0.36 + 0.91 * sweep, 0.8 + 0.1 * swing],
            BodyRoll => [
                0.6 + 0.25 * drift,
                0.79 + 0.66 * sweep + 0.46 * back,
                0.77 + 0.1 * swing,
            ],
            DoubleTap => [
                0.68 + 0.32 * sweep,
                2.12 + 0.56 * sweep + 0.44 * swing,
                0.82 + 0.1 * back,
            ],
            // Scoop down with the knees, then unfold palms first on the rise.
            Dip => cycle(
                t - 0.17 * side,
                4.,
                &[
                    [1.36, 1.86, 0.9],
                    [0.84, 0.78, 0.81],
                    [0.44, -0.24, 0.88],
                    [0.25, -0.52, 0.92],
                    [0.48, 0.18, 0.94],
                    [0.98, 1.08, 0.98],
                    [1.47, 1.66, 1.],
                    [1.66, 2.11, 0.97],
                ],
            ),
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
            // Arms spread to nearly a full body width, fold towards
            // the chest, then extend again with the other shoulder leading.
            Open => cycle(
                t - 0.09 * side,
                4.,
                &[
                    [1.50, 1.56, 1.],
                    [1.79, 1.64, 1.],
                    [1.31, 0.79, 0.81],
                    [0.83, -0.37, 0.74],
                    [0.47, -0.92, 0.93],
                    [0.57, -0.71, 0.86],
                    [0.73, 0.67, 0.75],
                    [1.18, 1.51, 0.92],
                ],
            ),
            Shoulder => cycle(
                beat - 0.12,
                2.,
                &[
                    [0.24, 0.40, 0.94],
                    [0.26, 0.68, 0.88],
                    [0.50, 1.38, 0.78],
                    [0.85, 2.28, 0.88],
                    [1.14, 3.04, 0.98],
                    [1.08, 2.92, 1.],
                    [0.77, 2.11, 0.83],
                    [0.42, 1.12, 0.86],
                ],
            ),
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
            StepTouch if lead => cycle(
                t - 0.1,
                4.,
                &[
                    [1.52, 1.73, 1.],
                    [1.18, 1.87, 0.92],
                    [0.67, 2.24, 0.85],
                    [0.28, 1.23, 0.7],
                    [0.35, 0.14, 0.94],
                    [0.18, 0.33, 0.98],
                    [0.51, 1.48, 0.78],
                    [1.24, 2.12, 0.92],
                ],
            ),
            HeelTap | TwoStep => cycle(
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
            upper,
            lower,
            projection,
            point: f32::from(self == Point && lead),
            open: match self {
                Lift | Open | Wave | Clap => ease((upper - 0.7) / 0.95),
                Dip | Skate => 0.7,
                Pump | Jack | Point if lead => 0.,
                _ => 0.38 + 0.28 * drift,
            },
            wrist: match self {
                Lift | Wave | SideRock => 0.31 * swing + 0.13 * drift,
                Shimmy | Roll | BodyRoll => 0.35 * back,
                Dip => -0.41 * sweep,
                _ => 0.,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_low_dip_a_heel_flick_and_a_two_handed_release_read_differently() {
        let low = Dip.pose(1.5, 1., 0., 0.);
        let high = Lift.pose(4., 1., 0., 0.);
        assert!(low.hip.y - Dip.pose(3.5, 1., 0., 0.).hip.y > 9.);
        assert!(Flick.pose(0.5, 1., 0., 0.).leg(-1.).2.y < -17.);
        for side in [-1., 1.] {
            assert!(low.arm(false, side).2.y > low.chest.y + 20.);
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
    fn full_body_reach_has_a_knee_lift_and_an_open_chest() {
        let open = Open.pose(0., 1., 0., 1.);
        let left = open.arm(false, -1.).2;
        let right = open.arm(false, 1.).2;
        assert!(right.x - left.x > 70.);
        let lift = Open.pose(0.5, 1., 0., 0.);
        assert!(lift.leg(-1.).2.y < -13.);
        assert_eq!(lift.leg(1.).2.y, -3.1);
        assert!(open.hip.y - lift.hip.y > 5.);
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
