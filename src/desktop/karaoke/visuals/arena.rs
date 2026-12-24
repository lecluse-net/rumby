use super::{LIGHT_PATTERN_BEATS, Rig, beam, halo};
use eframe::egui::{Color32, Mesh, Pos2, vec2};
use std::f32::consts::TAU;

impl Rig<'_> {
    pub(super) fn arena(&self, mesh: &mut Mesh, gain: f32) {
        let start = mesh.vertices.len();
        let h = self.sky.height();
        let unit = (h * 0.045).min(self.axes.x * 0.04);
        let at = |x: f32, y: f32| self.sky.center_top() + vec2(self.sign * self.axes.x * x, h * y);
        let [a, b, c, _] = self.show.style.palette();
        let beat = self.show.beats;
        let kick = self.lights.pulse;
        let sweep = (beat * TAU / 8.).sin();
        let wash = a.lerp_to_gamma(c, 0.5 + 0.5 * (beat * TAU / 32.).sin());
        let amber = Color32::from_rgb(255, 134, 54);
        let accent = b.lerp_to_gamma(amber, 0.45 + 0.35 * sweep);

        // Morph between a fan, crossing pairs, a parallel sweep and a wave.
        // Interpolate the aim itself so each head keeps one continuous shaft.
        let phrase = beat / LIGHT_PATTERN_BEATS;
        let t = (beat % LIGHT_PATTERN_BEATS / 2.).min(1.);
        let mix = t * t * (3. - 2. * t);
        for i in 0..6 {
            let u = (i as f32 + 0.5) / 6.;
            let phase = beat * TAU / 4. - u * 4.;
            let aim = |pattern: usize| match pattern % 4 {
                0 => u * (1. + 0.4 * sweep) - 0.23,
                1 => 0.78 - u * 1.28 + 0.24 * sweep,
                2 => u * 0.86 + self.sign * 0.48 * sweep,
                _ => 0.34 + 0.55 * phase.sin(),
            };
            let x = eframe::egui::lerp(aim(phrase as usize + 3)..=aim(phrase as usize), mix);
            let source = at(u * 0.89, 0.105);
            let target = self.ground(x, 0.13 + 0.08 * phase.cos());
            let chase = (0.5 + 0.5 * phase.cos()).powi(5);
            let brightness = 0.30 + 0.46 * chase + 0.24 * kick;
            let tint = if i % 3 == 1 { accent } else { wash };
            let radius = unit * (2.1 + chase + kick);
            let pool = mesh.vertices.len();
            halo(
                mesh,
                target,
                radius * 1.6,
                tint.gamma_multiply(brightness * 0.76),
            );
            for v in &mut mesh.vertices[pool..] {
                v.pos.y = target.y + (v.pos.y - target.y) * 0.18;
            }
            beam(
                mesh,
                source,
                source + (target - source) * 1.14,
                radius,
                tint.gamma_multiply(brightness * 0.8),
            );
            beam(
                mesh,
                source,
                target,
                radius * 0.22,
                tint.lerp_to_gamma(Color32::WHITE, 0.55)
                    .gamma_multiply(brightness * 0.58),
            );
            lamp(mesh, source, unit, tint, brightness);
        }

        for i in 0..4 {
            let u = i as f32 / 3.;
            let source = at(0.94, 0.19 + u * 0.37);
            let tilt = (beat * TAU / 8. + u * 2.).cos();
            let target = at(-0.48, 0.71 - u * 0.46 + tilt * 0.33);
            let brightness = 0.26 + 0.34 * tilt.powi(4) + kick * 0.4;
            let tint = if i % 2 == 0 { accent } else { wash };
            beam(
                mesh,
                source,
                target,
                unit * 1.45,
                tint.gamma_multiply(brightness * 0.66),
            );
            lamp(mesh, source, unit * 0.85, tint, brightness);
        }

        for v in &mut mesh.vertices[start..] {
            v.color = v.color.gamma_multiply(gain);
        }
    }
}

fn lamp(mesh: &mut Mesh, p: Pos2, size: f32, tint: Color32, power: f32) {
    halo(mesh, p, size * 2.8, tint.gamma_multiply(power * 0.68));
    halo(mesh, p, size * 0.72, tint);
    halo(
        mesh,
        p,
        size * 0.39,
        Color32::WHITE.gamma_multiply(0.52 + power * 0.48),
    );
}
