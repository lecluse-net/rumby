use super::{Cycle, Rig, beam, random_index};
use eframe::egui::{Color32, Mesh, Pos2, Rect, pos2};

pub(super) const OUTSET: f32 = 8.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) enum Spots {
    #[default]
    Wings,
    HighPair,
    Cross,
    Crown,
    Surround,
    Quiet,
    Fan,
    Ladder,
}

impl Cycle<Spots> {
    pub(super) fn advance_spots(&mut self, dt: f32, changed: bool, energy: f32, classical: bool) {
        use Spots::*;
        let patterns: &[Spots] = if classical || energy < 0.28 {
            &[Wings, Quiet, HighPair, Cross]
        } else if energy > 0.6 {
            &[Surround, Crown, Cross, Wings, Fan, Ladder]
        } else {
            &[Cross, HighPair, Wings, Crown, Fan]
        };
        let first = self.duration == 0.0;
        self.elapsed += dt;
        if first || changed || self.elapsed >= self.duration {
            let mut choices = patterns
                .iter()
                .copied()
                .filter(|p| first || *p != self.current);
            let count = choices.clone().count();
            let next = choices.nth(random_index(count)).unwrap();
            self.previous = if first { next } else { self.current };
            self.current = next;
            self.elapsed = 0.0;
            self.duration = (17.0 - 8.0 * energy + random_index(7) as f32) * super::AMBIENCE_HOLD;
        }
    }
}

#[derive(Clone, Copy)]
enum Mount {
    Top(f32),
    Side(f32),
    Bottom(f32),
}

impl Spots {
    fn mounts(self) -> &'static [Mount] {
        use Mount::*;
        match self {
            Self::Fan => &[Top(0.31), Top(0.46), Top(0.61), Top(0.76), Top(0.91)],
            Self::Ladder => &[Side(0.24), Side(0.38), Side(0.52), Side(0.66), Side(0.80)],
            Self::Quiet => &[],
            Self::Wings => &[Side(0.36)],
            Self::HighPair => &[Top(0.68)],
            Self::Cross => &[Side(0.23), Side(0.84)],
            Self::Crown => &[Top(0.38), Top(0.67), Top(0.94)],
            Self::Surround => &[Side(0.40), Side(0.66), Top(0.81), Bottom(0.57)],
        }
    }
}

impl Mount {
    fn source(self, bounds: Rect, sign: f32) -> Pos2 {
        let x = |u| bounds.center().x + sign * bounds.width() * 0.5 * u;
        match self {
            Self::Top(u) => pos2(x(u), bounds.top() - OUTSET),
            Self::Bottom(u) => pos2(x(u), bounds.bottom() + OUTSET),
            Self::Side(v) => pos2(x(1.0) + sign * OUTSET, bounds.top() + bounds.height() * v),
        }
    }
}

impl Rig<'_> {
    pub(super) fn spotlights(&self, mesh: &mut Mesh, spots: Spots, gain: f32, emphasis: f32) {
        let gold = Color32::from_rgb(255, 209, 127);
        for (index, mount) in spots.mounts().iter().enumerate() {
            let phase = self.show.motion * 1.25 + index as f32 * 1.85 + self.sign * 0.4;
            let source = mount.source(self.bounds, self.sign);
            let swing = (0.32 + 0.20 * emphasis) * phase.sin();
            let u = index as f32 * 0.25;
            let sweep = (self.show.beats * std::f32::consts::TAU / 8.).sin();
            let end = match mount {
                _ if spots == Spots::Fan => {
                    self.point(0.6 + (u - 0.5) * (0.38 + sweep) + 0.24 * sweep, 0.9)
                }
                _ if spots == Spots::Ladder => self.point(0.06, 0.55 - u * 1.2 + 0.45 * sweep),
                Mount::Top(_) => self.point(0.68 + swing, 0.87),
                Mount::Bottom(_) => self.point(0.65 + swing, -1.12),
                Mount::Side(v) => self.point(0.28 + swing, if *v < 0.5 { 0.64 } else { -0.89 }),
            };
            let tint = gold.lerp_to_gamma(self.tint, 0.26 + 0.23 * index as f32);
            let chase = if matches!(spots, Spots::Fan | Spots::Ladder) {
                let phase = self.show.beats * std::f32::consts::FRAC_PI_2 - u * 4.;
                0.28 + 0.72 * (0.5 + 0.5 * phase.cos()).powi(3)
            } else {
                1.
            };
            let width = self.axes.x * (0.14 + 0.04 * self.lights.pulse);
            let strength = gain * chase * (0.52 + 0.25 * emphasis + 0.14 * self.lights.pulse);
            beam(mesh, source, end, width, tint.gamma_multiply(strength));
            beam(
                mesh,
                source,
                end,
                width * 0.29,
                tint.lerp_to_gamma(Color32::WHITE, 0.5)
                    .gamma_multiply(strength * 0.42),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Spots::*;
    #[test]
    fn all_emitters_are_outside_the_stage() {
        let bounds = Rect::from_min_max(pos2(72.0, 56.0), pos2(920.0, 580.0));
        for (pattern, count) in [
            (Fan, 10),
            (Ladder, 10),
            (Quiet, 0),
            (Wings, 2),
            (HighPair, 2),
            (Cross, 4),
            (Crown, 6),
            (Surround, 8),
        ] {
            assert_eq!(pattern.mounts().len() * 2, count);
            for sign in [-1.0, 1.0] {
                for mount in pattern.mounts() {
                    let source = mount.source(bounds, sign);
                    assert_eq!(bounds.distance_to_pos(source), OUTSET);
                }
            }
        }
    }
    #[test]
    fn projector_positions_change_smoothly_with_playback() {
        let mut cycle = Cycle::default();
        for energy in [0.0, 0.45, 0.9] {
            cycle.advance_spots(0.0, false, energy, false);
            let old = cycle.current;
            cycle.advance_spots(cycle.duration, false, energy, false);
            assert_ne!(cycle.current, old);
            assert_eq!(cycle.layers()[0], (old, 1.0));
            cycle.advance_spots(1.5, false, energy, false);
            assert_eq!(cycle.layers()[1].1, 0.5);
        }
    }
}
