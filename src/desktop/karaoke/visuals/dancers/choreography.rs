//! Musical phrasing for the crowd. All choices derive from the beat and the
//! dancer's identity, so both karaoke windows see the same dance.
use super::super::{Style, Theme};

#[cfg(test)]
use super::steps::Pose;
#[cfg(test)]
use super::steps::{Move, Move::*};
use super::{Dancer, ease};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Steps {
    Club,
    Festival,
    Disco,
    Rock,
    Sway,
}

impl Steps {
    pub(super) fn for_style(style: Style) -> Self {
        use Theme::*;
        if style.festival {
            return Self::Festival;
        }
        match style.selection.main {
            Some(Disco | Funk | Latin | Pop | Reggae | World) => Self::Disco,
            Some(Rock | Metal | Rap | Darkwave) => Self::Rock,
            Some(Electro | Synthwave) => Self::Club,
            _ => Self::Sway,
        }
    }

    // Four groups of eight. Repeat the first motif after the answer,
    // then close on a step that can lead back into the personal repertoire.
    #[cfg(test)]
    pub(super) fn routine(self) -> [Move; 4] {
        match self {
            Self::Club => [ClubStep, Pull, ClubStep, Gather],
            Self::Festival => [TwoStep, Shuffle, TwoStep, DoubleTap],
            Self::Disco => [SideRock, CrossStep, SideRock, Shimmy],
            Self::Rock => [ToeTouch, Pull, ToeTouch, Bounce],
            Self::Sway => [HipSway, StepTouch, HipSway, SideRock],
        }
    }
}

pub(super) const CUE: f32 = 16.;
const GROUPS: usize = 6;

impl Dancer {
    // Leave twelve uninterrupted counts at full extension. Only one
    // group at a time gets the cue, even when the cast changes rows.
    pub(super) fn accent(&self) -> f32 {
        let t = (self.time - CUE * (self.cue % GROUPS) as f32).rem_euclid(CUE * GROUPS as f32);
        ease(t.min(CUE - t) / 2.)
    }

    #[cfg(test)]
    pub(super) fn phrase_pose(
        &self,
        t: f32,
        lead: f32,
        impulse: f32,
        sequence: impl Fn(i32) -> [Move; 4],
    ) -> Pose {
        let eighth = (t / 8.).floor() as i32;
        let sample = |i: i32| {
            let block = i.div_euclid(4);
            let step = sequence(block)[i.rem_euclid(4) as usize];
            step.pose(t, lead, self.seed, impulse)
        };
        // Finish the footwork before changing sides. Centre the dissolve
        // on the double support at the boundary, not on the lifted foot.
        let phase = t.rem_euclid(8.);
        let pose = sample(eighth);
        if phase < 1. {
            sample(eighth - 1).blend(pose, ease((phase + 1.) * 0.5))
        } else if phase > 7. {
            pose.blend(sample(eighth + 1), ease((phase - 7.) * 0.5))
        } else {
            pose
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{COUNT, roster::ROSTER, tests::dancer};
    use super::*;

    #[test]
    fn crowd_motion_on_regular_kicks() {
        use super::super::{Arm, Groove};
        // Average hip and wrist travel per beat, in hundredths of height.
        // Regular moderate kicks should sustain real steps while leaving
        // room for the dancers to move more on a stronger chorus.
        let [soft, medium, loud] = [0.32, 0.42, 0.7].map(|bass| {
            let mut travel = 0.;
            for person in &ROSTER {
                let mut d = dancer(Steps::Club);
                d.person = person;
                d.seed = person.seed();
                d.cue = person.seed() as usize + 1;
                let mut groove = Groove::default();
                let mut history = [Arm::default(); 2];
                let mut last = d.pose(0., 0.);
                for frame in 0..480 {
                    let pulse = f32::from(frame % 15 == 0);
                    groove.advance(1. / 30., 120., pulse, [0.05 + (bass - 0.05) * pulse; 2]);
                    d.time = groove.motion;
                    let mut p = d.pose(groove.bass, groove.accent);
                    p.limit_arms(Some(1. / 30.), &mut history);
                    if frame >= 240 {
                        travel += (p.hip - last.hip).length();
                        for side in [-1., 1.] {
                            travel += (p.arm(false, side).2 - last.arm(false, side).2).length();
                        }
                    }
                    last = p;
                }
            }
            travel / ROSTER.len() as f32 / 16.
        });
        assert!(soft > 0.55 * loud && soft < 0.9 * loud);
        assert!(
            medium > soft && loud > 1.05 * medium && (58.0..74.0).contains(&loud),
            "{soft} {medium} {loud}"
        );
    }

    #[test]
    fn neighbouring_gestures_keep_the_same_feet_and_bounce() {
        let mut d = dancer(Steps::Club);
        for person in &ROSTER {
            d.person = person;
            d.seed = person.seed();
            let lead = d.seed.cos().signum();
            let mut max_reach = 0_f32;
            let origin = d.pose(1., 0.).arm(false, lead).2;
            for frame in 0..=48 {
                d.time = 2. + frame as f32 / 12.;
                d.cue = 1;
                let first = d.pose(1., 0.);
                d.cue = 2;
                let reply = d.pose(1., 0.);
                assert_eq!(first.hip, reply.hip);
                for side in [-1., 1.] {
                    assert_eq!(first.leg(side), reply.leg(side));
                }
                let hand = |p: Pose| p.arm(false, lead).2;
                assert_eq!(hand(first), hand(reply));
                max_reach = max_reach.max((hand(first) - origin).length());
            }
            assert!(max_reach > 3., "{}", person.name);
        }
    }

    #[test]
    fn every_person_gets_a_turn_without_the_whole_floor_reaching_up() {
        let mut d = dancer(Steps::Festival);
        let mut turns = [0; COUNT];
        for i in 0..96 * 8 {
            d.time = i as f32 / 8.;
            let mut active = 0;
            for (slot, turn) in turns.iter_mut().enumerate() {
                d.cue = slot;
                let mix = d.accent();
                active += usize::from(mix > 0.);
                *turn += usize::from(mix == 1.);
            }
            assert!(active <= 3);
        }
        assert!(turns.iter().all(|&full| full >= 12 * 8));
    }

    #[test]
    fn disco_and_raised_arms_repeat_before_the_cue_ends() {
        for step in [Point, Jack] {
            let mut d = dancer(Steps::Disco);
            d.person = ROSTER.iter().find(|p| p.accent == step).unwrap();
            d.seed = d.person.seed();
            let lead = d.seed.cos().signum();
            let mut history = [super::super::Arm::default(); 2];
            let mut up = false;
            let mut reaches = 0;
            for frame in 0..16 * 30 {
                d.time = frame as f32 / 30.;
                let mut pose = d.pose(1., 0.);
                pose.limit_arms(Some(1. / 60.), &mut history);
                let high = pose.arm(false, lead).2.y < pose.head.y;
                if high && !up {
                    reaches += 1;
                }
                up = high;
            }
            assert!(reaches >= 3, "{step:?}: {reaches}");
        }
    }

    #[test]
    fn recurring_characters_keep_their_look_and_personal_repertoire() {
        assert_eq!(ROSTER.len(), 50);
        for (i, person) in ROSTER.iter().enumerate() {
            for other in &ROSTER[..i] {
                assert_ne!(person.name, other.name);
                assert_ne!((person.hair, person.outfit), (other.hair, other.outfit));
                assert_ne!(person.steps, other.steps);
            }
            let mut d = dancer(Steps::Club);
            d.person = person;
            d.seed = person.seed();
            d.time = 1.;
            d.cue = 3;
            let original = d.pose(1., 0.6);
            d.cue = 11;
            d.steps = Steps::Disco;
            let returning = d.pose(1., 0.6);
            assert_eq!(original.head, returning.head);
            for side in [-1., 1.] {
                assert_eq!(original.arm(false, side), returning.arm(false, side));
                assert_eq!(original.leg(side), returning.leg(side));
            }
        }
    }
}
