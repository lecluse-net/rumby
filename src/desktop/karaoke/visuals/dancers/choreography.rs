//! Musical phrasing for the crowd. All choices derive from the beat and the
//! dancer's identity, so both karaoke windows see the same dance.
use super::super::{Style, Theme};
use super::roster::Rhythm;
use super::steps::{Move, Move::*, Pose};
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

    // A short variation lets the same dancer respond to different genres.
    // Most phrases stay in their personal repertoire.
    fn variations(self) -> [Move; 5] {
        match self {
            Self::Club => [Skate, BodyRoll, TwoStep, DoubleTap, Shoulder],
            Self::Festival => [Dip, Flick, Shoulder, Roll, TwoStep],
            Self::Disco => [CrossStep, Shimmy, DoubleTap, StepTouch, Roll],
            Self::Rock => [Shoulder, HeelTap, Flick, Dip, SideRock],
            Self::Sway => [SideRock, StepTouch, BodyRoll, Skate, HeelTap],
        }
    }
}

impl Dancer {
    // Only one group of two or three gets a big gesture at a time. This
    // cue follows the person through a pass and fades on both downbeats.
    fn accent(&self) -> f32 {
        let t = (self.time - 8. * (self.cue % 6) as f32).rem_euclid(48.);
        ease(t.min(8. - t) / 2.)
    }

    pub(super) fn pose(&self, bass: f32, kick: f32) -> Pose {
        // Delay, phrase length, kick response and threshold for full steps.
        // A relaxed dancer stays on alternate beats even during the chorus.
        let (delay, span, strength, threshold) = match self.person.rhythm {
            Rhythm::Smooth => (0.055, 12., 0.52, 0.22),
            Rhythm::Bouncy => (0., 8., 1.15, 0.10),
            Rhythm::Grounded => (0.085, 12., 0.98, 0.18),
            Rhythm::Crisp => (-0.045, 8., 0.85, 0.12),
            Rhythm::Relaxed => (0.12, 16., 0.45, 0.28),
        };
        let t = self.time + 2. * (self.seed * 0.47).floor() - delay + 0.03 * self.seed.cos();
        let bar = t / span;
        let phrase = bar.floor() as i32;
        let transition = ease(1. - (1. - bar.rem_euclid(1.)) * span / 2.5);
        let energy = ease((bass - threshold - 0.05 * self.seed.sin()) / 0.62);
        let lead = self.seed.cos().signum();
        let [signature, second, third] = self.person.steps;
        let impulse = (kick * strength).min(1.);
        let solo = |phrase: i32| {
            let step = match phrase.rem_euclid(6) {
                0 | 2 | 4 => signature,
                1 => second,
                3 => third,
                _ => {
                    let options = self.steps.variations();
                    let i = self.seed as i32 + phrase.div_euclid(6);
                    let next = options[i.rem_euclid(options.len() as i32) as usize];
                    if next == signature { second } else { next }
                }
            };
            let side = if phrase.rem_euclid(4) < 2 {
                lead
            } else {
                -lead
            };
            let half = || step.pose(t * 0.5, side, self.seed, 0.35 * impulse);
            let full = || step.pose(t, side, self.seed, impulse);
            if self.person.rhythm == Rhythm::Relaxed {
                half()
            } else if energy >= 1. {
                full()
            } else {
                half().blend(full(), energy)
            }
        };
        let mut pose = solo(phrase);
        if transition > 0. {
            pose = pose.blend(solo(phrase + 1), transition);
        }
        let activity = ease((bass - 0.04) / 0.52);
        if activity < 1. {
            let rest = Sway.pose(t * 0.25 + self.seed, lead, self.seed, impulse);
            pose = rest.blend(pose, activity);
        }
        pose.carriage(self.person.rhythm, lead, t);
        let accent = self.accent() * energy;
        if accent > 0. {
            let highlight = self
                .person
                .accent
                .pose(self.time - delay, lead, self.seed, impulse);
            pose = pose.blend(highlight, accent);
        }
        self.duet(&mut pose, energy, kick);
        pose.ground();
        pose
    }

    // Neighbours catch each other's eye, mirror a short step, then return
    // to their own phrases. Stagger the pairs across the two full rows.
    fn duet(&self, pose: &mut Pose, energy: f32, kick: f32) {
        let Some(pair) = self.pair else { return };
        // Ease into a compact travelling step while both feet are still
        // home, then take the same time to settle on the other side.
        if let Some((time, mix)) = pair.prepare() {
            let step = Move::side_step(time, pair.toward, self.seed, kick);
            *pose = pose.blend(step, mix);
            return;
        }
        let Some((t, toward)) = pair.duet() else {
            return;
        };
        let step = [SideRock, DoubleTap, CrossStep][pair.phrase % 3];
        let mut together = step.pose(t, toward, self.seed, kick);
        together.face(toward);
        let mix = energy * ease(t.min(8. - t) / 1.8);
        *pose = pose.blend(together, mix);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{COUNT, roster::ROSTER, tests::dancer};
    use super::*;

    #[test]
    fn every_person_gets_a_turn_without_the_whole_floor_reaching_up() {
        let mut d = dancer(Steps::Festival);
        let mut turns = [0; COUNT];
        for i in 0..48 * 8 {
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
        assert!(turns.iter().all(|&full| full >= 4 * 8));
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
