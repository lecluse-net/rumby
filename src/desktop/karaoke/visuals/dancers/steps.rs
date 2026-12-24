//! Original beat-keyed poses for the silhouettes. Coordinates are in hundredths
//! of standing height. The feet share a stance across all dance phrases.
use super::super::{Style, Theme};
use super::{Dancer, ease};
use eframe::egui::{Vec2, lerp, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy)]
pub(super) enum Steps {
    Club,
    Disco,
    Rock,
    Sway,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Move {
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
}

use Move::*;

impl Steps {
    pub(super) fn for_style(style: Style) -> Self {
        use Theme::*;
        if style.festival {
            return Self::Club;
        }
        match style.selection.main {
            Some(Disco | Funk | Latin | Pop | Reggae | World) => Self::Disco,
            Some(Rock | Metal | Rap | Darkwave) => Self::Rock,
            Some(Electro | Synthwave) => Self::Club,
            _ => Self::Sway,
        }
    }

    fn program(self) -> [Move; 8] {
        match self {
            Self::Club => [Point, Jack, Open, Wave, TwoStep, Clap, Shoulder, Roll],
            Self::Disco => [Point, Shoulder, Open, Roll, Wave, StepTouch, Point, Clap],
            Self::Rock => [Jack, Shoulder, Wave, HeelTap, Jack, Open, Clap, StepTouch],
            Self::Sway => [
                Sway, TwoStep, Shoulder, StepTouch, Sway, HeelTap, TwoStep, Wave,
            ],
        }
    }
}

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
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub hip: Vec2,
    pub chest: Vec2,
    pub head: Vec2,
    pub tilt: f32,
    pub turn: f32,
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
    pub(super) fn limit_arms(&mut self, dt: Option<f32>, previous: &mut [Arm; 2]) {
        if let Some(dt) = dt {
            self.arms = std::array::from_fn(|i| previous[i].approach(self.arms[i], dt.min(0.083)));
        }
        *previous = self.arms;
    }

    fn blend(self, next: Self, t: f32) -> Self {
        let mix = |a, b| lerp(a..=b, t);
        Self {
            hip: lerp(self.hip..=next.hip, t),
            chest: lerp(self.chest..=next.chest, t),
            head: lerp(self.head..=next.head, t),
            tilt: mix(self.tilt, next.tilt),
            turn: mix(self.turn, next.turn),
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
            + down * (2.15 + sign * self.tilt * 0.23 - 1.40 * lift);
        let dir = |a: f32| down * a.cos() + outward * a.sin();
        let flexion = (arm.lower - elevation).clamp(-1.45, 2.1);
        let elbow = socket + dir(elevation) * 16.2;
        let wrist = elbow + dir(elevation + flexion) * (14.4 * arm.projection);
        let hand = dir(elevation + 0.86 * flexion);
        (socket, elbow, wrist, hand)
    }
}

impl Dancer {
    pub(super) fn pose(&self, bass: f32, kick: f32) -> Pose {
        // Neighbours share the beat, not the lead foot or the end of a phrase.
        let span = [8., 12., 16.][self.id % 3];
        let bar = self.time.rem_euclid(span * 8.) / span;
        let index = bar as usize + self.id * 3;
        let sequence = self.steps.program();
        let mov = |j: usize| sequence[(index + j) % sequence.len()];
        let lead = self.seed.cos().signum();
        let at = |m: Move| m.pose(self.time, lead, self.seed, kick);
        let mut active = at(mov(0));
        let transition = ease(1. - (1. - bar.fract()) * span / 2.5);
        if transition > 0. {
            active = active.blend(at(mov(1)), transition);
        }
        // All three rhythms share a clock. A break can cross a phrase
        // boundary and still land on the first beat of the next phrase.
        let energy = ease((bass - 0.18) / (0.74 + 0.05 * self.seed.sin()));
        let mut pose = active;
        if energy < 1. {
            let rest = Sway.pose(self.time * 0.25, lead, self.seed, kick);
            let easy = TwoStep.pose(self.time * 0.5, lead, self.seed, kick * 0.35);
            let relaxed = rest.blend(easy, 0.68 * ease((bass - 0.04) / 0.46));
            pose = relaxed.blend(active, energy);
        }
        // Two phrases may use different support feet. Keep the lower sole
        // down even during their overlap, instead of levitating for a frame.
        let floor = pose.feet[0].ankle.y.max(pose.feet[1].ankle.y);
        for foot in &mut pose.feet {
            foot.ankle.y += -3.1 - floor;
            let free = ease((-3.1 - foot.ankle.y) / 1.1);
            // Lock the loaded heel during bass and phrase crossfades.
            let home = foot.ankle.x.signum() * STANCE;
            foot.ankle.x = lerp(home..=foot.ankle.x, free);
            foot.pitch *= free;
        }
        pose
    }
}

const STANCE: f32 = 12.5;

impl Move {
    fn pose(self, t: f32, lead: f32, seed: f32, kick: f32) -> Pose {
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
        let settle = |lag| depth * (0.78 * compression(lag) + 0.66 * kick);
        let hip = vec2(lead * shift, -48. + settle(0.));
        let chest = vec2(
            hip.x + lead * lean,
            -77. + 0.016 * lean * lean + settle(0.055) + 0.8 * impact,
        );
        let nod = match self {
            Jack => 3.2,
            Sway => 0.45,
            _ => 1.5,
        };
        let head = vec2(
            chest.x + lead * (0.42 * lean + 1.6 * roll),
            -88.9 + 0.016 * lean * lean + settle(0.095) + nod * compression(0.14),
        );
        let feet = [-1., 1.].map(|sign| self.foot(t, sign * lead, lead));
        let arms = [-1., 1.].map(|sign| self.gesture(t, sign * lead, seed));
        Pose {
            hip,
            chest,
            head,
            tilt: lead * tilt,
            turn: lead * turn,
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
            Point | Roll | Jack | Wave | Clap | Sway => (0., [[0.; 3]; 3]),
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
            Roll => {
                let (s, c) = (beat * PI).sin_cos();
                [0.92 + 0.29 * c, 1.98 + 0.79 * s, 0.78 + 0.13 * c]
            }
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
