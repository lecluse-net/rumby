//! An illuminated mechanical sun, tiered arches and two banks of laser heads.
use super::{
    club::{Club, ease},
    halo, line,
};
use eframe::egui::{Color32, Mesh, Pos2, Vec2, vec2};
use std::f32::consts::{PI, TAU};

impl Club<'_> {
    pub(super) fn festival(&self, mesh: &mut Mesh, ornaments: f32) {
        let [_, b, c] = self.colors;
        let gold = Color32::from_rgb(255, 172, 54);
        let beat = self.beat;
        let t = beat % 32.;
        // Close the fans for the build, then release them over the downbeat.
        let open = ease(t / 1.5) * (1. - ease((t - 24.) / 8.));
        let drop = ease(t / 0.55) * (1. - ease((t - 1.) / 6.));
        if ornaments > 0. {
            let start = mesh.vertices.len();
            self.arches_and_sun(mesh, drop);
            for v in &mut mesh.vertices[start..] {
                v.color = v.color.gamma_multiply(ornaments);
            }
        }
        for sign in [-1., 1.] {
            let at = |x, y| self.at(sign * x, y);
            // Opposing banks pivot out of the way as a drone formation arrives.
            let origin = at(0.31, 0.64);
            for i in 0..12 {
                let u = i as f32 / 11.;
                let slope = (beat * TAU / 8. + self.drones * sign).sin();
                let x = 0.52 + 0.33 * slope + (u - 0.5) * open * 1.74;
                let tip = at(x + (0.76 + u * 0.55 - x) * self.drones, 0.04 + 0.23 * u);
                let color = if i % 4 == 0 {
                    Color32::WHITE
                } else {
                    c.lerp_to_gamma(b, u)
                };
                let chase = (0.5 + 0.5 * (beat * PI - u * 6.).cos()).powi(4);
                self.shaft(
                    mesh,
                    origin,
                    tip,
                    0.0027,
                    color,
                    (0.32 + 0.4 * chase + 0.28 * drop) * (0.4 + 0.6 * open),
                );
            }
            if t < 6. {
                for j in 0..3 {
                    let base = at(0.40 + 0.25 * j as f32, 0.675);
                    self.sparks(mesh, base, sign, t - j as f32 * 0.4, gold);
                }
            }
        }
    }

    fn arches_and_sun(&self, mesh: &mut Mesh, drop: f32) {
        let h = self.frame.height();
        let [a, b, c] = self.colors;
        let gold = Color32::from_rgb(255, 172, 54);
        let beat = self.beat;
        let audio = self.stage.lights;
        let portal = self.at(0., 0.405);
        let r = h * 0.159;
        halo(mesh, portal, r * 1.72, a.additive().gamma_multiply(0.52));
        // Two counter-rotating filigree wheels with independently chasing tips.
        for ring in 0..2 {
            let dir = if ring == 0 { 1. } else { -1. };
            let count = if ring == 0 { 24 } else { 16 };
            let radius = r * (1. - 0.37 * ring as f32);
            for k in 0..count {
                let angle = (k as f32 / count as f32 + dir * beat / 128.) * TAU;
                let ray = Vec2::angled(angle);
                let tangent = ray.rot90();
                let wave = (0.5 + 0.5 * (angle * 4. - dir * beat * PI / 2.).cos()).powi(3);
                let tip = portal + ray * radius * (1. + 0.14 * wave + 0.08 * audio.pulse);
                let color = gold
                    .lerp_to_gamma(c, ring as f32)
                    .additive()
                    .gamma_multiply(0.43 + 0.47 * wave);
                for sign in [-1., 1.] {
                    let elbow = portal + (ray * 0.77 + tangent * sign * 0.12) * radius;
                    line(mesh, tip, elbow, h * 0.0014, color);
                    line(mesh, elbow, portal + ray * radius * 0.52, h * 0.001, color);
                }
                halo(mesh, tip, 0.012 * h, color);
            }
        }
        for sign in [-1., 1.] {
            let at = |x, y| self.at(sign * x, y);
            // Scalloped LED ribs frame the animation and recede toward the DJ booth.
            for i in 0..7 {
                let u = i as f32 / 6.;
                let crest = at(
                    0.27 + 0.68 * u,
                    0.145 + 0.22 * u + 0.062 * (u * PI * 3.).sin(),
                );
                let foot = at(0.16 + u * 0.79, 0.675);
                let chase = (0.5 + 0.5 * (beat * TAU / 4. - u * 5.).cos()).powi(3);
                let tint = a.lerp_to_gamma(b, u).lerp_to_gamma(gold, 0.6 * chase);
                let lit = tint.additive().gamma_multiply(0.48 + 0.5 * chase);
                for flank in [-1., 1.] {
                    let pos = |t: f32| {
                        crest
                            + (foot - crest) * t
                            + vec2(h * flank * 0.083 * (PI * t).sin().max(0.).sqrt(), 0.)
                    };
                    let mut prev = crest;
                    for k in 1..=16 {
                        let p = pos(k as f32 / 16.);
                        line(mesh, prev, p, h * 0.0018, lit);
                        if flank > 0. {
                            let q = pos(k as f32 / 16.)
                                - vec2(h * 0.166 * (PI * k as f32 / 16.).sin().max(0.).sqrt(), 0.);
                            let level =
                                (0.5 + 0.5 * (k as f32 * 0.5 + beat * 1.7 - u * 4.).sin()).powi(4);
                            line(
                                mesh,
                                p,
                                q,
                                h * 0.0026,
                                tint.additive().gamma_multiply(0.08 + 0.32 * level),
                            );
                        }
                        prev = p;
                    }
                }
                self.lens(
                    mesh,
                    crest,
                    gold,
                    0.52 + 0.34 * chase + 0.14 * audio.sparkle,
                );
                if i % 2 == 0 {
                    let tip = at(
                        0.42 + u * 0.56 + 0.25 * (beat * TAU / 8. + u * 2.).sin(),
                        -0.07,
                    );
                    self.shaft(mesh, crest, tip, 0.025, c, 0.37 + 0.35 * chase + 0.2 * drop);
                }
            }
        }
    }

    fn sparks(&self, mesh: &mut Mesh, base: Pos2, sign: f32, age: f32, tint: Color32) {
        let h = self.frame.height();
        for i in 0..72 {
            let seed = i as f32 * 2.39996;
            let t = (age - i as f32 / 48.) / 3.;
            if !(0.0..1.).contains(&t) {
                continue;
            }
            let v = vec2(
                0.19 * seed.sin() + 0.065 * sign,
                -1.34 - 0.44 * (seed * 2.74).cos(),
            );
            let path = |u: f32| base + h * u * (v + vec2(0., 1.83 * u));
            let p = path(t);
            if p.y > base.y {
                continue;
            }
            let color = tint
                .lerp_to_gamma(Color32::WHITE, 0.6 * (1. - t))
                .additive();
            let gain = (1. - t * t) * (0.46 + 0.54 * self.energy);
            line(
                mesh,
                path((t - 0.022).max(0.)),
                p,
                h * 0.0012,
                color.gamma_multiply(gain),
            );
            halo(mesh, p, h * 0.007, color.gamma_multiply(gain * 0.6));
        }
    }
}
