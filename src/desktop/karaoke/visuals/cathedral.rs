// Shared light response and procedural nave.
use super::{Lights, Rig, beam, halo};
use eframe::egui::{self, Color32, Mesh};
const ROSE: f32 = 0.55;
const HORIZON: f32 = 0.742;

// Smooth all inputs, including stereo balance, before they reach the
// candles, windows and reflections. A short kick barely changes the light.
#[derive(Clone, Copy, Default)]
pub(super) struct Daylight {
    pub(super) levels: [f32; 2],
    pub(super) lights: Lights,
}

impl Daylight {
    pub(super) fn advance(&mut self, dt: f32, levels: [f32; 2], lights: Lights) {
        let rise = 1. - (-dt / 0.43).exp();
        let fall = 1. - (-dt / 1.2).exp();
        let ease = |value: &mut f32, target: f32| {
            *value += (target - *value) * if target > *value { rise } else { fall };
        };
        for (value, target) in self.levels.iter_mut().zip(levels) {
            ease(value, target);
        }
        for side in 0..2 {
            ease(&mut self.lights.bass[side], lights.bass[side]);
            ease(&mut self.lights.treble[side], lights.treble[side]);
        }
        ease(&mut self.lights.pulse, lights.pulse);
        ease(&mut self.lights.sparkle, lights.sparkle);
        ease(&mut self.lights.drive, lights.drive);
        self.lights.bpm = lights.bpm;
    }
}

// Keep daylight moving even during a sustained chord or a slow introduction.
pub(super) fn phase(show: &super::Show) -> f32 {
    show.seconds
        * if show.style.settings.gentle {
            0.19
        } else {
            0.59
        }
}

impl Rig<'_> {
    pub(super) fn cathedral(&self, mesh: &mut Mesh, gain: f32) {
        let phase = phase(self.show);
        let side = usize::from(self.sign > 0.);
        let bass = self.lights.bass[side];
        let high = self.lights.treble[side];
        let span = (self.bounds.aspect_ratio() / (16.0 / 9.0)).min(1.0);
        let at = |x: f32, y: f32| {
            egui::pos2(
                self.center.x + self.sign * x * self.axes.x / span,
                self.bounds.top() + y / HORIZON * (self.floor.top() - self.bounds.top()),
            )
        };
        let blue = Color32::from_rgb(89, 152, 255);
        let gold = Color32::from_rgb(255, 176, 77);
        let scale = self.axes.y;
        for (i, (x, y)) in [(0.81, 0.32), (0.69, 0.42), (0.34, 0.2), (0.18, 0.39)]
            .into_iter()
            .enumerate()
        {
            let p = phase * 0.8 + i as f32 * 1.6 + self.sign * 0.3;
            let light = 0.38 + 0.23 * p.sin() + 0.72 * high;
            let tint = blue.lerp_to_gamma(self.tint, 0.48);
            let from = at(x, y);
            let to = self.ground((x * 0.52 + 0.14 * p.cos()) / span, 0.5);
            halo(
                mesh,
                from,
                scale * 0.34,
                tint.gamma_multiply(gain * light * 0.31),
            );
            beam(
                mesh,
                from,
                to,
                scale * 0.29,
                tint.gamma_multiply(gain * light * 0.42),
            );
            halo(
                mesh,
                self.ground(x / span, 0.43),
                scale * 0.28,
                tint.gamma_multiply(gain * (0.09 + 0.27 * bass)),
            );
        }
        halo(
            mesh,
            at(0.0, ROSE),
            scale * 0.28,
            gold.gamma_multiply(gain * (0.075 + 0.23 * high)),
        );
        for x in [0.91, 0.75, 0.69, 0.5, 0.36, 0.25, 0.16] {
            let shimmer =
                (phase * 6.0 + x * 41.0).sin() * 0.09 + (phase * 11.0 + x * 23.0).sin() * 0.07;
            let flame = gold.gamma_multiply(gain * (0.23 + shimmer + 0.69 * bass));
            halo(
                mesh,
                at(x, if x > 0.9 { 0.63 } else { 0.715 }),
                scale * 0.13,
                flame,
            );
            for j in 0..18 {
                let t = j as f32 / 18.0;
                let drift = (phase * 2.0 + t * 39.0 + x * 18.0).sin() * 0.008;
                let pos = self.ground((x + drift) / span, t);
                halo(
                    mesh,
                    pos,
                    scale * (0.014 + 0.04 * t),
                    flame.gamma_multiply((1.0 - t) * 0.55),
                );
            }
        }
    }
}
