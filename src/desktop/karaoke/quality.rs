//! Only the render cadence varies. Music, choreography and lyrics keep their clocks.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    Auto,
    High,
    Balanced,
    Economy,
}

impl Quality {
    pub(super) fn crowd_tick(self, seconds: f32) -> u32 {
        match self {
            Self::Auto | Self::High => seconds.to_bits(),
            Self::Balanced => (seconds * 30.).floor() as u32,
            Self::Economy => (seconds * 20.).floor() as u32,
        }
    }
}

#[derive(Default)]
pub(super) struct Adaptive {
    level: Option<Quality>,
    last: Option<f64>,
    elapsed: f64,
    frames: u32,
    slow: u32,
    healthy: u32,
    pressure: i32,
}

impl Adaptive {
    pub fn current(&self, configured: Quality) -> Quality {
        if configured == Quality::Auto {
            self.level.unwrap_or(Quality::High)
        } else {
            configured
        }
    }

    pub fn observe(&mut self, now: f64, cpu: f64) {
        use Quality::*;
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let dt = now - last;
        // Ignore additional layout passes and break the streak on suspension.
        if dt <= 0. {
            return;
        }
        if dt > 0.5 {
            *self = Self {
                level: self.level,
                last: Some(now),
                ..Default::default()
            };
            return;
        }
        let level = self.current(Auto);
        self.elapsed += dt;
        self.frames += 1;
        // A 30 Hz display alone is not evidence that rendering is too costly.
        let interval_limit = match level {
            High => 0.040,
            Economy => 0.060,
            _ => 0.050,
        };
        let slow = dt > interval_limit || (dt > 0.025 && cpu > 0.0167);
        self.slow += u32::from(slow);
        // Economy itself requests a 33 ms delay. Allow for the next display refresh.
        let recovery_limit = if level == Economy { 0.052 } else { 0.036 };
        self.healthy += u32::from(dt < recovery_limit && cpu < 0.013);
        if self.elapsed < 2. {
            return;
        }
        // Six consecutive overloaded windows to step down, four good ones
        // to try the next level. Isolated stalls never accumulate.
        self.pressure = if self.slow * 4 >= self.frames * 3 {
            self.pressure.max(0) + 1
        } else if self.healthy * 10 >= self.frames * 9 {
            self.pressure.min(0) - 1
        } else {
            0
        };
        if self.pressure >= 6 || self.pressure <= -4 {
            self.level = Some(match (level, self.pressure > 0) {
                (High, true) | (Economy, false) => Balanced,
                (_, true) => Economy,
                (_, false) => High,
            });
            self.pressure = 0;
        }
        self.elapsed = 0.;
        self.frames = 0;
        self.slow = 0;
        self.healthy = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::{Adaptive, Quality::*};

    #[test]
    fn auto_favours_high_and_only_steps_down_under_sustained_load() {
        let mut a = Adaptive::default();
        let mut now = 0.;
        let mut run = |dt, count| {
            for _ in 0..count {
                now += dt;
                a.observe(now, 0.008);
            }
            a.current(Auto)
        };
        assert_eq!(run(1. / 30., 600), High);
        assert_eq!(run(0.0625, 176), High);
        assert_eq!(run(2., 1), High);
        assert_eq!(run(0.0625, 192), Balanced);
        assert_eq!(run(0.0625, 192), Economy);
        assert_eq!(run(0.05, 168), Balanced);
        assert_eq!(run(0.015625, 512), High);
        assert_eq!(a.current(Economy), Economy);
    }
}
