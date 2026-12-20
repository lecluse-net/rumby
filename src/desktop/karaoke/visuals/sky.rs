use super::{Rig, halo};
use eframe::egui::{Color32, Mesh, vec2};
use std::f32::consts::TAU;

impl Rig<'_> {
    // Layered translucent folds with a bright filament along each crest.
    pub(super) fn silk(&self, mesh: &mut Mesh, gain: f32) {
        let colors = self.show.style.palette();
        let phase = self.show.motion * 0.68;
        let size = self.sky.size() * 0.5;
        for layer in 0..4 {
            let offset = layer as f32 * 1.57;
            for step in 0..=96 {
                let x = step as f32 / 96.0;
                let wave = phase + 5.3 * x + offset;
                let fold = (phase * 0.45 - x * 3.2 + offset).cos();
                let y = wave.sin() * (0.18 + 0.36 * x) + 0.14 * fold;
                let p = self.sky.center() + size * vec2(self.sign * x, y);
                let width = size.y * (0.045 + 0.29 * fold.abs());
                let color = colors[layer].lerp_to_gamma(colors[(layer + 1) % 4], x);
                let light = gain * (0.76 + 0.20 * fold + 0.25 * self.lights.pulse);
                for (j, (v, alpha)) in [
                    (-0.25, 0.0),
                    (-0.08, 0.26),
                    (0., 1.),
                    (0.10, 0.52),
                    (0.5, 0.21),
                    (1., 0.),
                ]
                .into_iter()
                .enumerate()
                {
                    let i = mesh.vertices.len() as u32;
                    mesh.colored_vertex(
                        p + vec2(0., v * width),
                        color.gamma_multiply(light * alpha),
                    );
                    if step > 0 && j > 0 {
                        mesh.add_triangle(i - 7, i - 6, i);
                        mesh.add_triangle(i - 7, i, i - 1);
                    }
                }
            }
        }
    }

    pub(super) fn galaxy(&self, mesh: &mut Mesh, gain: f32) {
        let center = self.sky.center();
        let scale = self.sky.height().min(self.sky.width() * 0.61);
        let colors = self.show.style.palette();
        let time = self.show.motion * 0.12;
        let tilt = 0.46 + 0.12 * (time * 0.7).sin();
        let (s, c) = (0.32 * time.sin()).sin_cos();
        halo(
            mesh,
            center,
            scale * 0.36,
            colors[1].gamma_multiply(gain * 0.56),
        );
        halo(
            mesh,
            center,
            scale * 0.13,
            Color32::WHITE.gamma_multiply(gain * (0.66 + self.lights.pulse * 0.3)),
        );
        for i in 0..640 {
            let t = i as f32;
            let r = 0.025 + 0.72 * (t / 640.);
            let jitter = (t * 2.399963).sin();
            let angle = (i % 4) as f32 * TAU / 4. + 5.8 * r + time + jitter * 0.13;
            let (y, x) = angle.sin_cos();
            let z = r * y;
            let h = z * tilt + (t * 1.73).cos() * 0.019;
            let p = center + vec2(c * r * x - s * h, s * r * x + c * h) * (scale / (1. + 0.26 * z));
            let color = colors[i % 4].lerp_to_gamma(Color32::WHITE, 0.48 + 0.3 * jitter);
            let power =
                gain * (1. - r) * (1.04 + 0.35 * (time * 6. + t).sin() + 0.3 * self.lights.sparkle);
            let radius = (scale * 0.005).max(1.3) * (1.4 - z + jitter * 0.5);
            halo(mesh, p, radius, color.gamma_multiply(power));
            if i % 7 == 0 {
                halo(
                    mesh,
                    p,
                    4. * radius,
                    colors[i % 4].gamma_multiply(power * 0.25),
                );
            }
        }
    }

    pub(super) fn fireworks(&self, mesh: &mut Mesh, gain: f32) {
        let colors = self.show.style.palette();
        let size = self.sky.size();
        let scale = size.y.min(size.x * 0.59);
        // A new shell every two beats. Drag slows the sparks as they fall.
        for shell in 0..3 {
            let clock = self.show.beats / 6. + shell as f32 / 3.;
            let age = clock.fract();
            let seed = clock.floor() * 3. + shell as f32;
            let color = colors[seed as usize % 4];
            let origin = self.sky.center()
                + size * vec2(0.29 * (seed * 2.4).sin(), -0.09 + 0.12 * (seed * 4.5).cos());
            if age < 0.22 {
                let t = age / 0.22;
                let p = origin + vec2(0., (self.sky.bottom() - origin.y) * (1. - t).powi(2));
                halo(mesh, p, scale * 0.023, color.gamma_multiply(gain));
                halo(mesh, p, scale * 0.009, Color32::WHITE.gamma_multiply(gain));
                continue;
            }
            let t = (age - 0.22) / 0.78;
            let power = gain * (1. - t * t) * (0.82 + 0.18 * self.lights.pulse);
            halo(
                mesh,
                origin,
                scale * (0.07 + 0.28 * t),
                color.gamma_multiply(power * (1. - t).powi(4)),
            );
            for i in 0..68 {
                let a = i as f32 * 2.399963 + seed;
                let (s, c) = a.sin_cos();
                let velocity = vec2(c, s) * (0.29 + 0.09 * (a * 0.71).sin());
                for k in 0..6 {
                    let u = (t - k as f32 * 0.014).max(0.);
                    let p = origin
                        + scale * (velocity * (1. - (-3.6 * u).exp()) + vec2(0., 0.39 * u * u));
                    let tint = color.lerp_to_gamma(Color32::WHITE, if k == 0 { 0.64 } else { 0. });
                    halo(
                        mesh,
                        p,
                        (scale * 0.011).max(1.8),
                        tint.gamma_multiply(power * (1. - k as f32 / 6.)),
                    );
                }
            }
        }
    }
}
