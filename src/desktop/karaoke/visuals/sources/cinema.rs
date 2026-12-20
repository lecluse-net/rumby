use super::{Scene, beam, halo, stereo_gain};
use eframe::egui::{Color32, vec2};
use std::f32::consts::TAU;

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

        // Spray follows each waterfall's lip, horizontal throw and drop.
        for (index, (x, y, dx, dy, width)) in [
            (49., 123., 13., 73., 9.),
            (97., 215., 18., 123., 21.),
            (139., 170., 6., 52., 4.),
            (184., 248., 9., 65., 9.),
            (900., 192., -15., 63., 17.),
            (869., 269., -19., 65., 14.),
            (791., 281., -19., 74., 8.),
        ]
        .into_iter()
        .enumerate()
        {
            let phase = index as f32 * 2.3;
            let tint = if x < 150. { ivory } else { water };
            halo(
                &mut self.glow,
                point(x + dx, y + dy),
                unit * (26. + width),
                tint.gamma_multiply(local(x) * 0.44),
            );
            for i in 0..26 {
                let seed = i as f32 * 2.399 + phase;
                let t = (time * (0.75 + 0.18 * seed.sin()) + seed).fract();
                let path = |u: f32| point(x + width * seed.cos() + dx * u, y + dy * u * u);
                let color = tint.gamma_multiply(glint(x) * (t * TAU * 0.5).sin() * 0.79);
                beam(&mut self.glow, path(t), path(t - 0.09), unit * 2.5, color);
                halo(&mut self.glow, path(t), unit * 2.1, color);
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
