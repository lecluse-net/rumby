//! Original front-facing adaptations. One landing per count, then the
//! answer on the opposite side. All distances use the capture rig.
use super::{CHANNELS, ease};
use eframe::egui::lerp;

#[derive(Clone, Copy, Debug)]
pub(super) enum Phrase {
    Sweep,
    Lunge,
    Heel,
    Charleston,
    Run,
    Skater,
}

use Phrase::*;

#[derive(Clone, Copy)]
enum Arm {
    Rest,
    Guard,
    Draw,
    Out,
    Low,
    Across,
    Drive,
}
use Arm::*;

impl Arm {
    // Upper arm and forearm vectors, out and down. Pose::tracked adds
    // foreshortening and the elbow's response to a curling forearm.
    fn vectors(self) -> [f32; 4] {
        match self {
            Rest => [2., 15., -2., 11.],
            Guard => [2., 14., -5., -10.],
            Draw => [7., 13., -11., -2.],
            Out => [13., 2., 13., -2.],
            Low => [10., 11., 10., 8.],
            Across => [-3., 10., -13., -4.],
            Drive => [8., 6., 4., -11.],
        }
    }
}

// Moving foot, landing x, clearance, pelvic shift, lean, left and right arms.
// The other shoe stays at its last landing, including on repeated taps.
type Count = (usize, f32, f32, f32, f32, Arm, Arm);
const L: usize = 0;
const R: usize = 1;
const HOME: [f32; 2] = [-5., 5.];
const START: Count = (R, 5., 0., 0., 0., Guard, Guard);
const END: Count = (L, -5., 0., 0., 0., Rest, Rest);

impl Phrase {
    pub(super) const ALL: [Self; 6] = [Sweep, Lunge, Heel, Charleston, Run, Skater];

    fn counts(self) -> [Count; 8] {
        match self {
            // 1w4WKMMuy7s, 0–4 s: cross, reach low to the outside, gather.
            Sweep => [
                START,
                (R, -14., 6., -4., -3., Out, Guard),
                (R, 14., 8., -2., 4., Low, Low),
                (L, 0., 4., 6., -2., Across, Draw),
                (L, -14., 6., 2., -4., Low, Out),
                (R, 5., 6., -6., 2., Guard, Draw),
                (L, -5., 4., 2., 0., Draw, Guard),
                END,
            ],
            // 12–17 s: diagonal pulls into a wide base, then knee recovery.
            Lunge => [
                START,
                (L, -13., 4., -5., -4., Drive, Across),
                (R, 13., 5., 4., 4., Across, Drive),
                (R, 13., 0., 7., 4., Draw, Low),
                (L, -13., 0., -7., -4., Low, Draw),
                (R, 5., 11., -5., 2., Draw, Guard),
                (L, -5., 9., 3., -2., Guard, Draw),
                END,
            ],
            // R62YgZ0WF1Q, 0–6 s: two heel curls under the elbow pulls.
            Heel => [
                START,
                (R, 7., 12., -4., -3., Drive, Draw),
                (R, 7., 10., -3., 2., Guard, Drive),
                (L, -7., 12., 4., 3., Draw, Drive),
                (L, -7., 10., 3., -2., Drive, Guard),
                (R, 5., 5., -3., -2., Out, Draw),
                (L, -5., 5., 3., 2., Draw, Out),
                END,
            ],
            // WEx5wc4-jiY, 3–10 s: cross-taps and a high knee in opposition.
            Charleston => [
                START,
                (R, -14., 8., -4., -1., Low, Drive),
                (R, 6., 11., -3., 3., Guard, Low),
                (L, 14., 8., 4., 1., Drive, Low),
                (L, -6., 11., 3., -3., Low, Guard),
                (R, 5., 13., -4., 2., Drive, Rest),
                (L, -5., 13., 4., -2., Rest, Drive),
                END,
            ],
            // W9ArbE1FpUE, 69–77 s: running knees and the outward toe tap.
            Run => [
                START,
                (L, -3., 12., 3., -3., Rest, Drive),
                (R, 4., 12., -2., 3., Drive, Rest),
                (L, -3., 13., 2., -3., Rest, Drive),
                (R, 13., 7., -2., 4., Out, Low),
                (R, 5., 10., -2., 2., Drive, Rest),
                (L, -5., 12., 3., -2., Rest, Drive),
                END,
            ],
            // 179–187 s: low side drives, close and push off the other leg.
            Skater => [
                START,
                (R, 13., 5., 5., 4., Across, Low),
                (L, 3., 9., 8., 2., Draw, Out),
                (L, -13., 6., -3., -5., Low, Across),
                (R, -3., 9., -8., -2., Out, Draw),
                (R, 5., 6., 1., 4., Draw, Low),
                (L, -5., 5., 2., 0., Low, Draw),
                END,
            ],
        }
    }

    pub(super) fn sample(self, time: f32) -> [f32; CHANNELS] {
        let counts = self.counts();
        let mirror = time >= 8.;
        let t = (time - if mirror { 8. } else { 0. }).clamp(0., 8.);
        let i = (t as usize).min(7);
        let u = t - i as f32;
        let (moving, x, height, shift, lean, left, right) = counts[i];
        let (_, _, _, prev_shift, prev_lean, prev_left, prev_right) = counts[(i + 7) % 8];
        let mut feet = HOME;
        for &(foot, dest, ..) in &counts[..i] {
            feet[foot] = dest;
        }
        let swing = ease((u - 0.03) / 0.93);
        let lift = height * (std::f32::consts::PI * swing).sin().max(0.);
        feet[moving] = lerp(feet[moving]..=x, swing);
        let sign = if mirror { -1. } else { 1. };
        let mix = |a, b| lerp(a..=b, ease(u));
        let mut v = [0.; CHANNELS];
        // Move over the supporting shoe before the free leg peaks.
        let balance = mix(prev_shift, shift);
        let support = feet[1 - moving] * 0.62;
        v[0] = sign * lerp(balance..=support, 0.54 * (lift / 13.));
        v[1] = 1.6 + 0.22 * v[0].abs();
        v[2] = sign * mix(prev_lean, lean);
        v[3] = 1.6 * v[2];
        v[4] = -0.5 * v[2];
        v[5] = -0.32 * v[2];
        v[6] = 11.;
        v[7] = v[2] * 0.55;
        for (j, (from, to)) in [(prev_left, left), (prev_right, right)]
            .into_iter()
            .enumerate()
        {
            let k = if (j == L) ^ mirror { 8 } else { 17 };
            let side = if k == 8 { -1. } else { 1. };
            let a = from.vectors();
            let b = to.vectors();
            for c in 0..4 {
                v[k + c] = mix(a[c], b[c]) * if c % 2 == 0 { side } else { 1. };
            }
            v[k + 4] = v[k + 2] * 0.28;
            v[k + 5] = v[k + 3] * 0.28;
            v[k + 6] = sign * feet[j];
            let up = if j == moving { lift } else { 0. };
            v[k + 7] = up;
            // The heel folds out behind a low knee. A running knee
            // comes forward over the toe and the shoe tucks underneath.
            let (ankle, knee) = match self {
                Heel => (0.43, -0.18),
                Run | Charleston => (-0.22, 0.39),
                _ => (0., 0.25),
            };
            v[k + 6] += side * ankle * up;
            v[k + 8] = side * (1. + up * knee);
        }
        v
    }
}

#[test]
fn mirrored_phrases_return_home_and_keep_one_shoe_planted() {
    for phrase in Phrase::ALL {
        let home = phrase.sample(0.);
        assert_eq!(home, phrase.sample(8.));
        assert_eq!(home, phrase.sample(16.));
        let mut last = home;
        for i in 1..=16 * 60 {
            let time = i as f32 / 60.;
            let next = phrase.sample(time);
            assert!(next[15] == 0. || next[24] == 0.);
            for k in [14, 23] {
                let dx = (next[k] - last[k]).abs();
                assert!(dx < 0.85, "{phrase:?} {time} {dx}");
                if next[k + 1] == 0. && last[k + 1] == 0. {
                    assert!(dx < 0.001);
                }
            }
            last = next;
        }
    }
}
