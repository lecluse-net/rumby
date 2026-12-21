use super::super::strip;
use super::{Scene, beam, halo, stereo_gain};
use eframe::egui::{Color32, vec2};

const FALLS: [(f32, f32, f32, f32, f32); 17] = [
    (18., 218., 12., 58., 2.),
    (49., 124., 4., 71., 4.),
    (57., 126., 11., 73., 6.),
    (79., 217., 14., 108., 8.),
    (94., 214., 14., 117., 6.),
    (106., 216., 21., 129., 10.),
    (140., 171., 5., 52., 3.),
    (178., 246., 12., 64., 5.),
    (194., 252., 10., 64., 3.),
    (207., 334., 8., 41., 2.),
    (846., 220., -7., 42., 2.),
    (889., 193., -15., 63., 6.),
    (899., 191., -13., 61., 5.),
    (915., 187., -7., 61., 3.),
    (864., 270., -22., 66., 6.),
    (879., 266., -16., 60., 9.),
    (793., 280., -18., 76., 7.),
];

impl Scene<'_> {
    pub(super) fn cinema(&mut self) {
        let show = &self.stage.show;
        let audio = self.stage.lights;
        let gentle = show.style.settings.gentle;
        let time = show.seconds * if gentle { 0.4 } else { 1. };
        let light =
            (0.23 + 0.72 * show.warmth + 0.27 * audio.pulse) * if gentle { 0.45 } else { 1. };
        let levels = self.stage.levels;
        let local = |x: f32| light * stereo_gain(x / 480. - 1., levels);
        let glint = |x| local(x) * (0.52 + 0.65 * audio.sparkle);
        let sunset = local(771.);
        let scale = self.rect.size() / vec2(960., 540.);
        let unit = scale.x.min(scale.y);
        let origin = self.rect.min;
        let point = |x, y| origin + vec2(x, y) * scale;
        let gold = Color32::from_rgb_additive(255, 172, 78);
        let ivory = Color32::from_rgb_additive(255, 233, 176);
        let water = Color32::from_rgb_additive(118, 189, 255);

        // Gaps in the clouds cast shafts across the valley, away from the cliff.
        for i in 0..8 {
            let phase = i as f32 * 2.4;
            let x = 770. - i as f32 * 4.;
            let sway = 25. * (time * 0.49 + phase).sin();
            beam(
                &mut self.glow,
                point(x, 109.),
                point(725. - i as f32 * 66. + sway, 407.),
                unit * (38. + 18. * phase.sin() + 8. * audio.pulse),
                gold.gamma_multiply(
                    sunset
                        * (0.15
                            + 0.08 * (time + phase).cos()
                            + 0.09 * audio.sparkle * (time + phase).sin().powi(4)),
                ),
            );
        }
        halo(
            &mut self.glow,
            point(771., 109.),
            unit * 104.,
            gold.gamma_multiply(sunset * 0.34),
        );
        // Light the stonework with the original texture and the windows in gold.
        self.expose(vec2(437., 47.), vec2(37., 36.), sunset * 0.59);
        for (i, (x, y)) in [
            (826., 124.),
            (847., 119.),
            (865., 122.),
            (889., 119.),
            (903., 109.),
            (922., 117.),
            (921., 143.),
            (943., 139.),
        ]
        .into_iter()
        .enumerate()
        {
            let glow = local(x) * (0.58 + 0.23 * (time * 2. + i as f32 * 1.7).sin());
            halo(
                &mut self.glow,
                point(x, y),
                unit * 17.,
                gold.gamma_multiply(glow),
            );
            halo(
                &mut self.glow,
                point(x, y),
                unit * 3.,
                ivory.gamma_multiply(glow),
            );
        }

        // Trace the separate channels around the rocks in the 960 × 540 painting.
        // Each entry gives the lip, horizontal throw, drop and half-width.
        for (x, y, dx, dy, width) in FALLS {
            let gain = local(x);
            let spray = gain * (width / 7.).min(1.);
            let tint = if x < 240. { ivory } else { water };
            let (shade, foam) = if x < 240. {
                (
                    Color32::from_rgb(90, 79, 106),
                    Color32::from_rgb(255, 247, 220),
                )
            } else {
                (
                    Color32::from_rgb(45, 70, 105),
                    Color32::from_rgb(201, 230, 255),
                )
            };
            let path = |t: f32| point(x + dx * (1. - (1. - t).powi(3)), y + dy * t * t);
            // Longer drops take longer to reach the rocks. At a fixed phase a
            // crest travels down the sheet, stretching as it gains speed.
            let duration = dy.sqrt() * 0.145;
            let clock = time / duration;
            strip(&mut self.glow, 40, 8, |t, u| {
                let phase = (t - clock) * 23. + x;
                let curl = (phase + u * 3.).sin() + 0.42 * (phase * 2.3 - u * 5.).sin();
                let froth =
                    (0.46 + 0.31 * curl + 0.25 * (phase * 0.63 + u * 12.).cos()).clamp(0., 1.);
                let offset = width * (u * (0.65 + 0.55 * t) + 0.13 * t * curl);
                let pos = path(t) + vec2(offset * scale.x, 0.);
                let edge = (1. - u.abs().powi(3)) * (t * 9.).min(1.) * ((1. - t) * 5.).min(1.);
                let color = shade.lerp_to_gamma(foam, froth);
                (pos, color.gamma_multiply(edge * gain * 0.83))
            });

            // Thin bright threads break up before impact. Keep their tails
            // downstream of the lip, even on the first frame of a new cycle.
            for i in 0..10 {
                let seed = x + i as f32 * 2.399;
                let t = (clock * (1. + 0.09 * seed.sin()) + seed).fract();
                let offset = vec2(width * scale.x * 0.88 * seed.cos(), 0.);
                let color = tint
                    .gamma_multiply(glint(x) * 0.54 * (width / 5.).min(1.) * (4. * t * (1. - t)));
                beam(
                    &mut self.glow,
                    path(t) + offset,
                    path((t - 0.085).max(0.)) + offset,
                    unit * width * 0.18,
                    color,
                );
            }

            // Mist rises and spreads toward the lake. Droplets leave the
            // impact point on short ballistic arcs within the same bank.
            let foot = path(1.);
            for i in 0..9 {
                let seed = i as f32 * 2.399 + x;
                let age = (time * (0.32 + 0.06 * seed.cos()) + seed).fract();
                let drift = width * (1.6 * seed.sin() + age * dx.signum());
                let pos = foot + scale * vec2(drift, -age * (9. + width) + 3. * seed.cos());
                let radius = unit * (5. + width) * (0.6 + 1.4 * age);
                let opacity = spray * 0.11 * (4. * age * (1. - age));
                halo(&mut self.glow, pos, radius, tint.gamma_multiply(opacity));

                let t = (time * 1.45 + seed).fract();
                let arc = vec2(
                    2. * width * t * seed.cos(),
                    -(4. + width) * 4. * t * (1. - t),
                );
                halo(
                    &mut self.glow,
                    foot + scale * arc,
                    unit * 1.4,
                    tint.gamma_multiply(spray * (1. - t) * 0.52),
                );
            }
        }

        // Broken ribbons of light broaden towards the near shore.
        for (x, tint) in [
            (125., ivory),
            (194., gold),
            (710., gold),
            (792., water),
            (866., water),
        ] {
            for i in 0..32 {
                let seed = i as f32 * 2.399 + x;
                let t = (i as f32 + 0.5) / 32.;
                let wave = time * 2.4 + seed;
                let pos = point(
                    x + (9. + 30. * t) * seed.sin() + 4. * wave.sin(),
                    392. + t * 78. + wave.cos(),
                );
                let color = tint.gamma_multiply(glint(x) * (0.32 + 0.29 * wave.sin()));
                let offset = vec2((6. + 15. * t) * scale.x, 0.);
                for end in [pos - offset, pos + offset] {
                    beam(&mut self.glow, pos, end, unit * (0.75 + 1.4 * t), color);
                }
            }
        }
    }
}
