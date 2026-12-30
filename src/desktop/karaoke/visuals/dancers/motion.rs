//! Live phrases. Six joint samples per musical count, in quarter units
//! of the silhouette rig. Generated offline by tools/dance_motion.py.
mod phrases;
use super::choreography::Steps;
use phrases::Phrase;

#[derive(Clone, Copy)]
enum Take {
    Capture(usize),
    Phrase(Phrase),
}

impl Take {
    fn joints(self, phase: f32) -> [f32; CHANNELS] {
        match self {
            Self::Capture(id) => sample(id, phase),
            Self::Phrase(p) => p.sample(phase),
        }
    }
}
use super::roster::Rhythm;
use super::steps::{Move, Pose};
use super::{Dancer, ease};

const SAMPLES: usize = 96;
const CHANNELS: usize = 26;
const TRACKS: &[u8; 30 * SAMPLES * CHANNELS] = include_bytes!("motion.bin");

fn sample(track: usize, time: f32) -> [f32; CHANNELS] {
    let frame = (time * 6.).clamp(0., (SAMPLES - 1) as f32);
    let i = frame as usize;
    let u = frame.fract();
    // Convex cubic basis: no overshoot, and a stationary shoe stays still.
    let weights = [
        (1. - u).powi(3),
        4. - 6. * u * u + 3. * u * u * u,
        1. + 3. * u + 3. * u * u - 3. * u * u * u,
        u * u * u,
    ];
    let mut out = [0.; CHANNELS];
    for (j, w) in [i.saturating_sub(1), i, i + 1, i + 2]
        .into_iter()
        .zip(weights)
    {
        let start = (track * SAMPLES + j.min(SAMPLES - 1)) * CHANNELS;
        for (v, b) in out.iter_mut().zip(&TRACKS[start..start + CHANNELS]) {
            *v += (*b as i8) as f32 * (w / 24.);
        }
    }
    out
}

// Delays are in musical counts. The hips take the load first, followed
// by the shoulders and finally the hands. No change to the playback clock.
struct Impulse {
    load: f32,
    shoulders: f32,
    hands: f32,
    strength: f32,
}

impl Impulse {
    fn new(t: f32, rhythm: Rhythm, seed: f32, intensity: f32) -> Self {
        // Emphasise different beats of the bar. Leave a lighter recovery
        // count even when the bass stays at maximum throughout a chorus.
        let (pattern, delay) = match rhythm {
            Rhythm::Bouncy => ([1.22, 0.73, 1.08, 0.86], 0.085),
            Rhythm::Crisp => ([0.65, 1.32, 0.56, 1.21], 0.065),
            Rhythm::Grounded => ([1.28, 0.54, 1.13, 0.62], 0.105),
            Rhythm::Smooth => ([0.77, 1.04, 0.58, 0.96], 0.125),
            Rhythm::Relaxed => ([1.02, 0.46, 0.83, 0.54], 0.14),
        };
        let stroke = |time: f32| {
            // Sink into contact, then push off and coast through the upbeat.
            let beat = time + 0.27;
            let u = beat.rem_euclid(1.);
            let index = beat.floor().rem_euclid(4.) as usize;
            let push = ease(u / 0.36) * (1. - ease((u - 0.36) / 0.48));
            pattern[index] * push
        };
        let delay = delay * (1. + 0.15 * seed.sin());
        Self {
            load: stroke(t),
            shoulders: stroke(t - delay),
            hands: stroke(t - delay * 1.8),
            strength: intensity,
        }
    }

    fn apply(&self, track: Take, phase: f32) -> [f32; CHANNELS] {
        let mut v = track.joints(phase);
        let drive = self.strength;
        if drive == 0. {
            return v;
        }
        let lag = track.joints(phase - 0.14);
        // Transfer weight towards the planted foot. With both feet down
        // use the captured lateral travel to choose the loaded side.
        let lift = v[15] - v[24];
        let planted = ease(lift.abs() / 4.);
        let support = (1. - planted) * (v[0] / 6.).tanh() + planted * lift.signum();
        let weight = self.load * drive;
        v[0] += 1.9 * support * weight;
        v[1] += drive * (4.6 * self.load - 1.15);
        // Chest resists the transfer briefly. Head stays steadier than
        // the hips during the initial compression.
        let inertia = drive * (self.load - self.shoulders);
        v[2] += (lag[0] - v[0]) * 0.36 * drive;
        v[4] -= support * self.shoulders * drive * 2.2;
        v[6] += 2.1 * inertia;
        for (k, side) in [(8, -1.), (17, 1.)] {
            let loaded = 0.5 + 0.5 * support * side;
            v[k + 8] += side * loaded * weight * 1.9;
            // The opposite elbow leads on the push. Let the wrist finish
            // the swing while the elbow is already settling.
            let punch = drive * (1. - 0.78 * loaded);
            v[k] += side * 4.2 * punch * self.shoulders;
            v[k + 1] -= 3.4 * punch * self.shoulders;
            v[k + 3] += 4.8 * punch * (self.shoulders - self.hands);
        }
        v
    }
}

impl Dancer {
    // Every performer alternates personal phrases with responses to the
    // genre. Select complete takes, never a set of independent limb loops.
    fn take(&self, block: i32) -> Take {
        use Move::*;
        let block = block.max(0);
        let hash = (self.seed * 10000.) as usize;
        let choice = hash.wrapping_add(block.unsigned_abs() as usize * 7);
        // Spread new phrases across the crowd instead of having everyone
        // change repertoire on the same downbeat.
        if (hash + block as usize) % 3 == 1 {
            use Phrase::*;
            let options: &[Phrase] = if block % 2 == 0 {
                &Phrase::ALL
            } else {
                match self.steps {
                    Steps::Club => &[Sweep, Heel, Skater, Lunge],
                    Steps::Disco => &[Charleston, Sweep, Heel],
                    Steps::Festival => &[Run, Skater, Charleston],
                    Steps::Rock => &[Lunge, Run, Heel],
                    Steps::Sway => &[Sweep, Lunge, Skater],
                }
            };
            return Take::Phrase(options[(hash / 3 + block as usize / 3) % options.len()]);
        }
        let options: &[usize] = if block.rem_euclid(2) == 0 {
            match self.person.steps[block.div_euclid(2).rem_euclid(3) as usize] {
                Skate | Gather | StepTouch => &[0, 6, 7, 13, 18, 21],
                ToeTouch | TwoStep | DoubleTap => &[4, 13, 10, 14, 20, 24],
                CrossStep | SideRock => &[8, 15, 16, 19, 6, 28],
                HipSway | Bounce => &[19, 21, 14, 17, 22, 8],
                _ => &[3, 7, 12, 18, 26, 20],
            }
        } else {
            match self.steps {
                Steps::Club => &[0, 4, 6, 7, 13, 14, 18, 20, 21, 28],
                Steps::Disco => &[6, 7, 14, 16, 19, 20, 22, 24, 26, 28],
                Steps::Rock => &[4, 6, 8, 13, 12, 15, 17, 19, 26, 28],
                Steps::Festival => &[4, 6, 7, 8, 13, 14, 19, 20, 18, 24],
                Steps::Sway => &[0, 6, 16, 3, 21, 19, 17, 22, 23, 28],
            }
        };
        Take::Capture(options[choice % options.len()])
    }

    pub(super) fn pose(&self, bass: f32, kick: f32) -> Pose {
        let (delay, size) = match self.person.rhythm {
            Rhythm::Smooth => (0.055, 1.),
            Rhythm::Bouncy => (0., 1.09),
            Rhythm::Grounded => (0.085, 0.96),
            Rhythm::Crisp => (-0.045, 1.04),
            Rhythm::Relaxed => (0.12, 0.88),
        };
        let lead = self.seed.cos().signum();
        // Stagger on whole counts. Every window uses the same song clock.
        let t = self.time - delay;
        let time = t + 2. * (self.seed * 0.94).floor();
        let block = (time / 16.).floor() as i32;
        let phase = time.rem_euclid(16.);
        let intensity = (bass / 0.95).clamp(0., 1.).sqrt() * ease(bass / 0.16);
        let reach = size * (0.18 + 0.82 * intensity);
        let impulse = Impulse::new(t, self.person.rhythm, self.seed, intensity);
        let perform = |n, phase| {
            let joints = impulse.apply(self.take(n), phase);
            Pose::tracked(joints, lead, reach, kick, self.person.rhythm)
        };
        let mut pose = perform(block, phase);
        // Replant each foot in turn when two clips differ in stance.
        if phase < 1. {
            pose = perform(block - 1, 16.).transition(pose, (phase + 1.) * 0.5);
        } else if phase > 15. {
            pose = pose.transition(perform(block + 1, 0.), (phase - 15.) * 0.5);
        }
        let energy = ease((bass - 0.16) / 0.52);
        if let Some(pair) = self.pair {
            if let Some((time, mix)) = pair.prepare() {
                let step = Move::side_step(time, pair.toward, self.seed, kick);
                pose = pose.transition(step, mix);
            } else if let Some((time, toward)) = pair.duet() {
                let mut together = Pose::tracked(
                    impulse.apply(
                        [
                            Take::Capture(7),
                            Take::Phrase(Phrase::Charleston),
                            Take::Capture(20),
                            Take::Phrase(Phrase::Skater),
                        ][pair.phrase % 4],
                        time,
                    ),
                    toward,
                    reach,
                    kick,
                    self.person.rhythm,
                );
                together.face(toward);
                let mix = energy * ease(time.min(8. - time) / 2.);
                pose = pose.transition(together, mix);
            }
        }
        // Keep the repeated crowd cues. The remaining gestures come from
        // the same take as the steps, including their preparation and rest.
        let cue = self.accent();
        let step = self.person.accent;
        if cue > 0. && self.repeat_reach && matches!(step, Move::Point | Move::Jack) {
            pose.accent(step.pose(t, lead, self.seed, kick), cue);
        }
        pose.ground();
        pose
    }
}

#[cfg(test)]
pub(super) fn showcase(index: usize, time: f32, rhythm: Rhythm) -> Pose {
    let impulse = Impulse::new(time, rhythm, 0., 1.);
    let joints = impulse.apply(Take::Phrase(Phrase::ALL[index]), time);
    let mut pose = Pose::tracked(joints, 1., 1., (-5. * time.fract()).exp(), rhythm);
    pose.ground();
    pose
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulses_leave_footwork_and_quiet_passages_intact() {
        for track in 0..30 {
            for frame in 0..16 * 24 {
                let t = frame as f32 / 24.;
                let raw = sample(track, t);
                let apply = |power| {
                    Impulse::new(t, Rhythm::Bouncy, 0., power).apply(Take::Capture(track), t)
                };
                assert_eq!(apply(0.), raw);
                let accented = apply(1.);
                for i in [14, 15, 23, 24] {
                    assert_eq!(accented[i], raw[i]);
                }
                if (raw[15] - raw[24]).abs() >= 4. {
                    assert!((accented[0] - raw[0]) * (raw[15] - raw[24]) >= 0.);
                }
            }
        }
    }

    #[test]
    fn hips_lead_shoulders_then_hands_and_leave_room_to_recover() {
        use Rhythm::*;
        for rhythm in [Bouncy, Crisp, Grounded, Smooth, Relaxed] {
            let mut peaks = [(0., 0); 3];
            let mut loads = [0_f32; 4];
            for (beat, load) in loads.iter_mut().enumerate() {
                for frame in 0..100 {
                    // Include the anticipation of this beat, not the next one.
                    let t = beat as f32 + frame as f32 / 100. - 0.27;
                    let impulse = Impulse::new(t, rhythm, 0., 1.);
                    *load = load.max(impulse.load);
                    for (peak, value) in
                        peaks
                            .iter_mut()
                            .zip([impulse.load, impulse.shoulders, impulse.hands])
                    {
                        if value > peak.0 {
                            *peak = (value, frame);
                        }
                    }
                    if frame == 92 {
                        assert_eq!(impulse.load, 0.);
                    }
                }
            }
            assert!(peaks[0].1 < peaks[1].1 && peaks[1].1 < peaks[2].1);
            assert!(loads[0].max(loads[1]) > 1.3 * loads[0].min(loads[1]));
        }
    }
}
