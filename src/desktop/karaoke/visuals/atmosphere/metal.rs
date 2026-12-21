use super::super::{halo, stereo_gain, strip};
use super::{Burst, Mist, Stage, power};
use eframe::egui::{Color32, Mesh, Pos2, Rect, Shape, Ui, Vec2, vec2};
use std::f32::consts::TAU;

// Positions in the 800 × 450 artwork. Keep clear of the four spotlight lenses.
// Furnace openings on the side towers, the gear galleries and the high bridge.
const FIRES: [(f32, f32, f32); 3] = [(94., 114., 32.), (146., 135., 43.), (242., 48., 24.)];
const DECK: f32 = 333.;
// Mirrored pairs fan away from the lyrics. Alternate an outside-in chase
// with a full-width hit. Delays stay on the music clock.
// (x, y, slope) from the outer foreground corners towards the stage.
const BANKS: [(f32, f32, f32); 4] = [
    (36., 449., 0.08),
    (104., DECK, -0.23),
    (183., DECK, -0.16),
    (219., DECK, 0.02),
];
const JET_SCALE: f32 = 0.5;
const FLAME_SPEED: f32 = 0.5;

fn nozzles(burst: Burst) -> impl Iterator<Item = (f32, f32, f32, f32)> {
    BANKS
        .into_iter()
        .enumerate()
        .map(move |(i, (x, y, slope))| {
            let delay = if burst.alternate { i as f32 * 0.14 } else { 0. };
            (x, y, slope, burst.age - delay)
        })
}

// A wave travels along the deck every two beats. The two wings answer
// each other, while actual drum hits lift all eight jets together.
fn dance(stage: &Stage, bank: usize, sign: f32) -> (f32, f32, f32) {
    let show = &stage.show;
    let phase = TAU * (show.beats * 0.5 - bank as f32 * 0.125);
    let wave = 0.5 + 0.5 * (phase - sign * 0.86).cos();
    let sway = (phase * 0.5 + sign * 0.7).sin();
    let kick = show.jets.kick;
    let bed = 44. + 70. * show.warmth + 32. * show.energy;
    let height = bed + (26. + 36. * show.energy) * wave + 88. * kick;
    let brightness = 0.55 + 0.23 * wave + 0.32 * kick;
    (height * JET_SCALE, sway * (0.07 + 0.04 * kick), brightness)
}

// Slow rolls of smoke continue between bass hits. Hot smoke catches the
// firelight at the opening, then cools as it spreads above the galleries.
pub(super) fn smoke(mist: &mut Mist, stage: &Stage) {
    let gentle = stage.show.style.settings.gentle;
    let time = stage.show.seconds * if gentle { 0.4 } else { 1. };
    let artwork = stage.show.style.image().is_some();
    let canvas = vec2(800., 450.);
    for sign in [-1., 1.] {
        let mut vent = |x: f32, y: f32, height: f32, slope: f32, density: f32, offset: Vec2| {
            for i in 0..7 {
                let seed = x + sign * 4.1 + i as f32 * 2.4;
                let t = (time * 0.21 + i as f32 / 7. + x * 0.03 + sign * 0.14).rem_euclid(1.);
                let drift =
                    slope * (2.55 * t).min(1.2) + t * (0.34 * (time * 0.87 + seed).sin() + 0.12);
                let center = vec2(
                    400. + sign * (x + drift * height - 400.),
                    y - height * t * 2.55,
                ) + offset * (1. - t).powi(2);
                let radius =
                    (height * (0.23 + 0.91 * t)).min(((center.x - 400.).abs() - 34.) * 0.64);
                let opacity = (t * 7.).min(1.) * (1. - t) * (0.84 + 0.32 * stage.show.warmth);
                let color = Color32::from_rgb(240, 98, 36)
                    .lerp_to_gamma(Color32::from_rgb(159, 154, 158), (t * 2.3).min(1.));
                for k in 0..8 {
                    let phase = seed + k as f32 * 2.4;
                    let curl = Vec2::angled(phase + time * 0.67) * (0.36 + 0.2 * phase.sin());
                    let size = radius * (0.73 + 0.23 * (phase + time).sin());

                    mist.puff(
                        (center + curl * radius) / canvas,
                        Vec2::splat(size) / canvas,
                        color.gamma_multiply(opacity * density),
                    );
                }
            }
        };
        if artwork {
            for (x, y, height) in FIRES {
                vent(x, y, height, 0.08, 0.49, Vec2::ZERO);
            }
            vent(52., 139., 51., 0.12, 0.46, Vec2::ZERO);
            vent(86., DECK, 84., 0., 0.39, Vec2::ZERO);
        }
        if !gentle {
            for (i, (x, y, slope)) in BANKS.into_iter().enumerate() {
                let (height, sway, _) = dance(stage, i, sign);
                // Only the fresh smoke follows the tongue. Older clouds keep
                // drifting instead of stretching with every drum hit.
                let reach = height * 0.34;
                vent(
                    x,
                    y,
                    76.,
                    slope,
                    0.23,
                    vec2(sign * (slope + sway), -1.) * reach,
                );
            }
        }
    }
}

pub(super) fn plumes(mist: &mut Mist, stage: &Stage) {
    for burst in stage.show.jets.bursts.iter().rev() {
        if burst.strength == 0. || burst.age > 5.4 {
            continue;
        }
        for (x, y, slope, elapsed) in nozzles(*burst) {
            for sign in [-1., 1.] {
                for i in 0..7 {
                    let age = elapsed - i as f32 * 0.21;
                    if !(0.0..3.6).contains(&age) {
                        continue;
                    }
                    let seed = i as f32 * 2.4 + x + sign;
                    let rise = 1. - (-2.4 * age).exp();
                    let drift = age * (0.028 * seed.sin() + 0.016 * (age * 3. + seed).cos());
                    let center = vec2(
                        0.5 + sign * (0.5 - x / 800. + drift - slope * rise * 0.16),
                        y / 450.
                            - rise
                                * (0.23 + 0.17 * burst.strength - 0.029 * i as f32
                                    + 0.028 * seed.cos())
                            - age * 0.045,
                    );
                    let radius = vec2(0.018 + 0.034 * age, 0.08 + 0.055 * age);
                    let tint = Color32::from_rgb(255, 113, 34)
                        .lerp_to_gamma(Color32::from_rgb(146, 145, 153), (age * 1.3).min(1.));
                    let density = (1. - age / 3.6).powi(2) * (0.48 + 0.38 * burst.strength);
                    for k in 0..5 {
                        let offset = Vec2::angled(seed + k as f32 * 2.4 + age * sign);
                        mist.puff(
                            center + offset * radius * 0.61,
                            radius * (0.76 + 0.22 * offset.y),
                            tint.gamma_multiply(0.30 * density),
                        );
                    }
                }
            }
        }
    }
}

fn lava(mesh: &mut Mesh, origin: Pos2, scale: Vec2, time: f32, gain: f32) {
    // Flight time grows more slowly than distance as the stream accelerates.
    // Stop at the top rail so the ironwork stays in front of the liquid.
    strip(mesh, 56, 16, |t, u| {
        let flight = (t + 0.05).sqrt();
        let phase = flight * 24. - time * 14.;
        let ripple = (phase + u * 9.).sin() + 0.5 * (phase * 2.4 - u * 17.).cos();
        let x = 43. + 18. * (1. - (-6. * t).exp()) + u * (12. + 4. * t) + ripple * 1.5;
        let y = 138. + t * 155. + 4. * u;
        let heat = (0.48 + 0.32 * ripple + 0.24 * (phase * 0.52 + u * 23.).sin()).clamp(0., 1.);
        let color = Color32::from_rgb(177, 32, 2)
            .lerp_to_gamma(Color32::from_rgb(255, 166, 9), (heat * 1.7).min(1.))
            .lerp_to_gamma(Color32::from_rgb(255, 249, 146), heat.powi(4));
        let edge = ((1. - u.abs()) * 4.).min(1.) * (t * 15.).min(1.) * ((1. - t) * 12.).min(1.);
        (
            origin + scale * vec2(x, y),
            color.gamma_multiply(gain * edge),
        )
    });
}

fn flame(mesh: &mut Mesh, base: Pos2, scale: Vec2, time: f32, height: f32, slope: f32, gain: f32) {
    halo(
        mesh,
        base + scale * vec2(slope, -1.) * height * 0.32,
        height * scale.y * 0.78,
        Color32::from_rgb_additive(255, 61, 4).gamma_multiply(0.32 * gain),
    );
    for strand in -2..=2 {
        let s = strand as f32;
        let phase = time * FLAME_SPEED * 18. + s * 3.7;
        let length = height * (1. - 0.18 * s.abs()) * (0.94 + 0.10 * phase.sin());
        strip(mesh, 25, 6, |t, u| {
            let wave = phase - 11. * t;
            let curl = wave.sin() + 0.44 * (wave * 2.7 + s).cos();
            let width = (0.038 + t * 0.16) * (1. - t) * (1. + 0.26 * curl);
            let x = height * (s * t * 0.066 + t * curl * 0.045 + width * u);
            let heat = (1. - u.abs()) * (1. - t * t);
            let tint = Color32::from_rgb_additive(255, 39, 2)
                .lerp_to_gamma(Color32::from_rgb_additive(255, 202, 71), heat * heat);
            (
                base + scale * vec2(x + slope * length * t, -length * t),
                tint.gamma_multiply(gain * heat * 0.91),
            )
        });
    }
}

// The distant furnaces burn across a grate. Each tongue has its own
// frequency, but shares the same rising eddies as its neighbours.
fn furnace(mesh: &mut Mesh, base: Pos2, scale: Vec2, time: f32, size: f32, draft: f32, gain: f32) {
    let span = scale * (size * 0.8);
    let clock = time * FLAME_SPEED;
    let amber = Color32::from_rgb_additive(255, 91, 12);
    halo(
        mesh,
        base - vec2(0., span.y * 0.25),
        span.y * 0.84,
        amber.gamma_multiply(0.54 * gain),
    );
    for i in -4..=4 {
        let lane = i as f32 * 0.25;
        let seed = i as f32 * 2.399;
        let phase = clock * (10. + 2.7 * seed.sin()) + seed;
        let length = draft * (1. - 0.39 * lane.abs()) * (0.90 + 0.14 * phase.sin());
        strip(mesh, 24, 6, |t, u| {
            let flow = clock * 10. - 8. * t + lane * 2.;
            let curl = phase - 13. * t;
            let split = (curl.sin() * 0.5 + 0.5) * t;
            let bend = t * (0.07 + 0.085 * flow.sin() + 0.05 * curl.cos());
            let width = (0.085 + 0.08 * t) * (1. - t) * (1. - 0.82 * split);
            let x = lane * 0.18 + bend + width * u;
            let y = lane * 1.6 / size - length * t;
            let heat = (1. - u.abs()) * (1. - t) * (1. - 0.58 * split) * (t * 18.).min(1.);
            let tint = Color32::from_rgb_additive(255, 31, 2)
                .lerp_to_gamma(Color32::from_rgb_additive(255, 213, 92), heat * heat);
            (
                base + span * vec2(x, y),
                tint.gamma_multiply(gain * heat * 1.24),
            )
        });

        let age = (clock * (1.1 + 0.28 * seed.sin()) + seed).rem_euclid(1.);
        let drift = lane * 0.18 + age * (0.14 + 0.10 * (phase + age * 5.).sin());
        let pos = base + span * vec2(drift, -draft * (0.37 + 0.94 * age));
        halo(
            mesh,
            pos,
            span.y * (0.024 + 0.014 * seed.cos()),
            amber.gamma_multiply(gain * 4. * age * (1. - age)),
        );
    }
}

pub(in super::super) fn paint(
    ui: &Ui,
    rect: Rect,
    bounds: Rect,
    stage: &Stage,
    fade: f32,
    artwork: bool,
) {
    let power = power(stage, fade);
    if power <= 0. {
        return;
    }
    let gentle = stage.show.style.settings.gentle;

    let mut mesh = Mesh::default();
    for sign in [-1., 1.] {
        let origin = if sign > 0. {
            rect.left_top()
        } else {
            rect.right_top()
        };
        let scale = rect.size() * vec2(sign / 800., 1. / 450.);
        let gain = power * stereo_gain(-sign, stage.levels);
        let time = stage.show.seconds * if gentle { 0.4 } else { 1. } + sign * 2.3;
        if artwork {
            lava(&mut mesh, origin, scale, time, gain);
            for (x, y, height) in FIRES {
                let phase = time + x;
                let draft = 0.76
                    + 0.41 * stage.show.warmth
                    + 0.14 * (phase * 2.4).sin()
                    + 0.32 * stage.show.jets.kick;
                furnace(
                    &mut mesh,
                    origin + scale * vec2(x, y),
                    scale,
                    phase,
                    height,
                    draft,
                    gain,
                );
            }
            flame(
                &mut mesh,
                origin + scale * vec2(86., DECK),
                scale,
                time,
                (55. + stage.show.warmth * 58. + 39. * stage.show.jets.kick) * JET_SCALE,
                0.,
                gain,
            );
        }
        if gentle {
            continue;
        }
        for (i, (x, y, slope)) in BANKS.into_iter().enumerate() {
            let (height, sway, brightness) = dance(stage, i, sign);
            flame(
                &mut mesh,
                origin + scale * vec2(x, y),
                scale,
                time + x,
                height,
                slope + sway,
                gain * brightness,
            );
        }
    }
    if !mesh.is_empty() {
        ui.painter_at(bounds).add(Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::karaoke::ambience::Theme;

    #[test]
    fn towers_keep_smoking_between_hits_without_covering_the_center() {
        let mut stage = Stage::default();
        stage.show.style.selection.main = Some(Theme::Metal);
        let draw = |stage: &Stage| {
            let mut mist = Mist::new();
            smoke(&mut mist, stage);
            mist.pixels
        };
        let still = draw(&stage);
        stage.show.seconds = 1.;
        let moved = draw(&stage);
        let width = super::super::WIDTH;
        let height = super::super::HEIGHT;
        for wing in [0..width / 3, 2 * width / 3..width] {
            assert!((0..height / 3).any(|row| wing.clone().any(|x| {
                let i = row * width + x;
                moved[i][3] > 10. && moved[i] != still[i]
            })));
        }
        assert!(moved.chunks_exact(width).all(|row| row[width / 2][3] == 0.));
        // Check the region directly above each opening, before any bass hit.
        for (x, y) in [
            (52., 139.),
            (94., 114.),
            (146., 135.),
            (242., 48.),
            (219., DECK),
            (36., 449.),
        ] {
            for source in [x, 800. - x] {
                let col = (source * width as f32 / 800.) as usize;
                let row = (y * height as f32 / 450.) as usize;
                assert!(
                    (row.saturating_sub(16)..row).any(|r| {
                        moved[r * width + col - 4..r * width + col + 4]
                            .iter()
                            .any(|p| p[3] > 15.)
                    }),
                    "missing smoke above {source}, {y}"
                );
            }
        }
    }

    #[test]
    fn furnace_flames_move_within_the_reduced_footprint() {
        let draw = |time| {
            let mut mesh = Mesh::default();
            furnace(&mut mesh, Pos2::ZERO, Vec2::splat(1.), time, 40., 1., 1.);
            assert!(mesh.is_valid());
            assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
            // The halo and escaping sparks can rise above the flame tips.
            let top = mesh.vertices.iter().map(|v| -v.pos.y).fold(0., f32::max);
            assert!(top >= 32. && top <= 40. * 0.8 * 1.35);
            mesh.vertices
        };
        assert_ne!(draw(0.), draw(0.35));
    }

    #[test]
    fn lava_moves_between_the_spout_and_rail() {
        let draw = |time| {
            let mut mesh = Mesh::default();
            lava(&mut mesh, Pos2::ZERO, Vec2::splat(1.), time, 1.);
            assert!(mesh.is_valid());
            assert!(
                mesh.vertices
                    .iter()
                    .all(|v| (134.0..=297.).contains(&v.pos.y))
            );
            mesh.vertices
        };
        assert_ne!(draw(0.), draw(0.1));
    }

    #[test]
    fn flames_keep_dancing_and_follow_kicks_during_smoke_cooldown() {
        let mut stage = Stage::default();
        for bank in 0..BANKS.len() {
            let mut min = f32::MAX;
            let mut max = 0_f32;
            for frame in 0..240 {
                stage.show.beats = frame as f32 / 30.;
                let (height, _, light) = dance(&stage, bank, 1.);
                assert!(height > 20. && light > 0.5);
                min = min.min(height);
                max = max.max(height);
            }
            assert!(max - min > 12.5);
        }
        let step = |stage: &mut Stage, pulse| stage.show.jets.advance(1. / 60., pulse, 0.7);
        step(&mut stage, 1.);
        for _ in 0..29 {
            step(&mut stage, 0.);
        }
        let before = dance(&stage, 0, 1.).0;
        step(&mut stage, 1.);
        for _ in 0..6 {
            step(&mut stage, 0.);
        }
        assert!(dance(&stage, 0, 1.).0 > before + 12.5);
        assert!(stage.show.jets.bursts[0].age > 0.5);
    }

    #[test]
    fn metal_hit_staggers_banks_and_leaves_smoke_until_it_disperses() {
        let mut stage = Stage::default();
        stage.show.style.selection.main = Some(Theme::Metal);
        stage.lights.pulse = 0.9;
        stage.show.advance(1, 0., stage.levels, stage.lights);
        let smoke = |stage: &Stage| {
            let mut mist = Mist::new();
            plumes(&mut mist, stage);
            mist.pixels.iter().any(|p| p[3] > 0.)
        };
        let burst = stage.show.jets.bursts[0];
        assert!(burst.strength > 0.);
        assert_eq!(
            nozzles(burst).filter(|(_, _, _, age)| *age >= 0.).count(),
            1
        );
        assert_eq!(
            nozzles(Burst {
                alternate: false,
                ..burst
            })
            .filter(|(_, _, _, age)| *age == 0.)
            .count(),
            4
        );
        stage.show.jets.advance(2.4, 0., 0.);
        assert!(smoke(&stage));
        stage.show.jets.advance(3., 0., 0.);
        assert!(!smoke(&stage));
        stage.show.style.settings.gentle = true;
        stage.show.advance(1, 4.5, stage.levels, stage.lights);
        assert_eq!(stage.show.jets.bursts[0].strength, 0.);
    }
}
