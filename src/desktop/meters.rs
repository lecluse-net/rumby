use crate::audio::SPECTRUM_BANDS;
use crate::desktop::i18n::tr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    Align2, Color32, Pos2, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, epaint::Mesh,
    lerp, pos2,
};

use super::appearance::{Palette, palette};
use super::view::PLAYBACK_PADDING;

const READINGS: usize = 8 + SPECTRUM_BANDS;
const MIN_DB: f32 = -40.0;
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const STALE_AFTER: Duration = Duration::from_millis(120);
const PEAK_MAX_AGE: Duration = Duration::from_millis(64);
const RELEASE_SECONDS: f32 = 0.06;
// Let the Rap skyline fall by half in about 210 ms between hits.
const SPECTRUM_RELEASE_SECONDS: f32 = 0.30;

// Left, right, bass and treble share the same peak capture and frame clock.
const RELEASE_TIMES: [f32; 8] = [
    RELEASE_SECONDS,
    RELEASE_SECONDS,
    0.080,
    0.10,
    0.080,
    0.080,
    0.10,
    0.10,
];
type Reading = ([f32; READINGS], Instant);

#[derive(Clone, Copy, Default)]
pub(super) struct Lights {
    pub spectrum: [f32; SPECTRUM_BANDS],
    pub drive: f32,
    pub bpm: f32,
    pub kick_bpm: Option<f32>,
    pub pulse: f32,
    pub sparkle: f32,
    pub bass: [f32; 2],
    pub treble: [f32; 2],
}

#[derive(Default)]
pub(super) struct Rhythm {
    bass_floor: f32,
    bass_history: [f32; 6],
    variation: f32,
    cooldown: u8,
    since_hit: u32,
    intervals: [u32; 3],
    heard_hit: bool,
    cadence: f32,
    lights: Lights,
}

impl Rhythm {
    // One update per 10 ms PCM window, independent of UI refresh and pipe buffering.
    pub fn update(&mut self, bass: f32, treble: f32) -> Lights {
        self.since_hit += 1;
        // Compare adjacent 30 ms windows. Relative change keeps kicks visible
        // over sustained bass, while the moving noise floor discounts ripple.
        self.bass_history.rotate_left(1);
        self.bass_history[5] = bass * bass;
        let rms = |samples: &[f32]| (samples.iter().sum::<f32>() / 3.0).sqrt();
        let before = rms(&self.bass_history[..3]);
        let now = rms(&self.bass_history[3..]);
        let rise = (now - before) / (before + 0.045);
        let threshold = 0.05 + 2.4 * self.variation;
        self.variation += (rise.abs().min(0.25) - self.variation) * 0.025;
        self.cooldown = self.cooldown.saturating_sub(1);
        let hit = self.cooldown == 0 && now > 0.012 && rise > threshold;
        if hit {
            self.cooldown = 8;
        }
        self.bass_floor += (bass - self.bass_floor) * 0.065;
        let light = &mut self.lights;
        // Use a longer cooldown for tempo than for double-kick accents.
        light.pulse = if hit {
            (0.55 + (rise - threshold) * 4.0).min(1.0)
        } else {
            0.0
        };
        if hit && self.since_hit >= 22 {
            // Only a regular bass pattern may override the tagged tempo
            // for the dancers. Measure intervals on the PCM clock.
            if self.heard_hit {
                self.intervals.rotate_left(1);
                self.intervals[2] = self.since_hit;
                let shortest = *self.intervals.iter().min().unwrap();
                let longest = *self.intervals.iter().max().unwrap();
                light.kick_bpm = (shortest >= 32 && longest <= 100 && longest - shortest <= 3)
                    .then(|| 18_000. / self.intervals.iter().sum::<u32>() as f32);
            }
            if self.heard_hit && (25..=120).contains(&self.since_hit) {
                let bpm = 6000.0 / self.since_hit as f32;
                light.bpm = if light.bpm == 0.0 {
                    bpm
                } else {
                    light.bpm * 0.75 + bpm * 0.25
                };
            }
            self.heard_hit = true;
            let speed = ((75.0 - self.since_hit as f32) / 32.0).clamp(0.0, 1.0);
            self.cadence += (speed - self.cadence) * 0.48;
            self.since_hit = 0;
        }
        if self.since_hit > 160 {
            light.bpm = 0.0;
            light.kick_bpm = None;
            self.intervals = [0; 3];
            self.heard_hit = false;
        }
        if self.since_hit > 65 {
            self.cadence *= 0.96;
        }
        let energy = (self.bass_floor * 16.0).min(1.0);
        light.drive += (self.cadence * (0.45 + 0.55 * energy) - light.drive) * 0.025;
        light.sparkle = (treble * 18.0).min(1.0);
        *light
    }
}

struct PendingLevels {
    lights: Lights,
    latest: Reading,
    peaks: [(f32, Instant); READINGS],
}

#[derive(Clone, Default)]
pub(super) struct MeterFeed(Arc<Mutex<Option<PendingLevels>>>);

impl MeterFeed {
    #[cfg(test)]
    fn report(&self, db: [f32; 2], now: Instant) -> bool {
        self.report_audio(db, Lights::default(), now)
    }

    pub fn report_audio(&self, db: [f32; 2], lights: Lights, now: Instant) -> bool {
        let [left, right] = db.map(scale);
        let mut levels = [0.; READINGS];
        levels[..8].copy_from_slice(&[
            left,
            right,
            lights.pulse,
            lights.sparkle,
            lights.bass[0],
            lights.bass[1],
            lights.treble[0],
            lights.treble[1],
        ]);
        levels[8..].copy_from_slice(&lights.spectrum);
        let mut pending = self.0.lock().unwrap();
        // Request just one repaint until the UI takes this batch.
        let needs_repaint = pending.is_none();
        let batch = pending.get_or_insert_with(|| PendingLevels {
            lights,
            latest: (levels, now),
            peaks: levels.map(|level| (level, now)),
        });
        batch.lights = lights;
        batch.latest = (levels, now);
        // Keep short hits even when several readings arrive before the next paint.
        for ((peak, time), level) in batch.peaks.iter_mut().zip(levels) {
            if level >= *peak || now.saturating_duration_since(*time) >= PEAK_MAX_AGE {
                *peak = level;
                *time = now;
            }
        }
        needs_repaint
    }

    fn take(&self) -> Option<PendingLevels> {
        self.0.lock().unwrap().take()
    }
}

#[derive(Default)]
pub(super) struct VuMeters {
    feed: Option<MeterFeed>,
    target: Option<Reading>,
    needles: [f32; 2],
    pub lights: Lights,
    last_frame: Option<Instant>,
}

impl VuMeters {
    pub fn start(&mut self) -> MeterFeed {
        self.target = None;
        self.lights.spectrum.fill(0.);
        let feed = MeterFeed::default();
        self.feed = Some(feed.clone());
        feed
    }

    pub fn levels(&self) -> [f32; 2] {
        self.needles
    }

    pub fn stop(&mut self) {
        self.feed = None;
        self.target = None;
    }

    fn animate(&mut self, now: Instant) -> Option<Duration> {
        let peaks = if let Some(batch) = self.feed.as_ref().and_then(MeterFeed::take) {
            self.lights.drive = batch.lights.drive;
            self.lights.bpm = batch.lights.bpm;
            self.lights.kick_bpm = batch.lights.kick_bpm;
            self.target = Some(batch.latest);
            batch.peaks.map(|(peak, time)| {
                if now.saturating_duration_since(time) < PEAK_MAX_AGE {
                    peak
                } else {
                    0.0
                }
            })
        } else {
            [0.0; READINGS]
        };
        self.target = self
            .target
            .filter(|(_, time)| now.saturating_duration_since(*time) < STALE_AFTER);
        if self.target.is_none() {
            self.lights = Lights {
                spectrum: self.lights.spectrum,
                ..Lights::default()
            };
        }
        let targets = self.target.map_or([0.0; READINGS], |(levels, _)| levels);
        let elapsed = self
            .last_frame
            .replace(now)
            .map_or(FRAME_INTERVAL, |time| now.saturating_duration_since(time));
        let mut moving = false;
        let [left, right] = &mut self.needles;
        let [bl, br] = &mut self.lights.bass;
        let [tl, tr] = &mut self.lights.treble;
        let values = [
            left,
            right,
            &mut self.lights.pulse,
            &mut self.lights.sparkle,
            bl,
            br,
            tl,
            tr,
        ];
        for (((value, target), peak), seconds) in values
            .into_iter()
            .chain(&mut self.lights.spectrum)
            .zip(targets)
            .zip(peaks)
            .zip(
                RELEASE_TIMES
                    .into_iter()
                    .chain(std::iter::repeat(SPECTRUM_RELEASE_SECONDS)),
            )
        {
            let delta = *value - target;
            let level = if delta < 0.002 {
                target
            } else {
                target + delta * (-elapsed.as_secs_f32() / seconds).exp()
            };
            *value = level.max(peak);
            moving |= *value > target;
        }
        if moving {
            Some(FRAME_INTERVAL)
        } else {
            // Even a steady last reading must fall back to zero if the stream goes quiet.
            self.target
                .filter(|(levels, _)| levels.iter().any(|&level| level > 0.0))
                .map(|(_, time)| STALE_AFTER.saturating_sub(now.saturating_duration_since(time)))
        }
    }

    pub fn refresh(&mut self, ctx: &eframe::egui::Context) {
        if let Some(delay) = self.animate(Instant::now()) {
            ctx.request_repaint_after(delay);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.refresh(ui.ctx());
        left_meter(ui, self.needles[0]);
        right_meter(ui, self.needles[1]);
    }
}

const METER_SIZE: Vec2 = Vec2::new(108.0, 38.0);

fn left_meter(ui: &mut Ui, level: f32) {
    meter(
        ui,
        tr("VU G"),
        tr("Canal gauche · niveau RMS en dBFS"),
        level,
    );
}

fn right_meter(ui: &mut Ui, level: f32) {
    meter(
        ui,
        tr("VU D"),
        tr("Canal droit · niveau RMS en dBFS"),
        level,
    );
}

pub(super) fn with_timeline(ui: &mut Ui, [left, right]: [f32; 2], timeline: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = METER_SIZE.y;
        left_meter(ui, left);
        let width = (ui.available_width() - METER_SIZE.x - ui.spacing().item_spacing.x).max(0.0);
        ui.allocate_ui(Vec2::new(width, METER_SIZE.y), timeline);
        right_meter(ui, right);
    });
}

fn scale(db: f32) -> f32 {
    ((db - MIN_DB) / -MIN_DB).clamp(0.0, 1.0)
}

fn meter(ui: &mut Ui, label: &str, tooltip: &str, level: f32) {
    const RED: Color32 = Color32::from_rgb(161, 17, 48);
    let colors = palette(ui);
    let (bezel_color, edge, pin) = if colors == Palette::RUMBY {
        (
            Color32::from_rgb(43, 28, 32),
            Color32::from_rgb(110, 78, 57),
            Color32::from_rgb(224, 157, 70),
        )
    } else {
        (colors.background, colors.border, colors.accent)
    };
    let (ink, face_colors) = if colors.dark {
        (
            Color32::from_rgb(69, 40, 29),
            [
                Color32::from_rgb(202, 153, 96),
                Color32::from_rgb(255, 218, 157),
                Color32::from_rgb(233, 163, 73),
            ],
        )
    } else {
        (
            colors.text,
            [
                Color32::from_rgb(241, 239, 235),
                Color32::from_rgb(255, 254, 251),
                Color32::from_rgb(247, 244, 239),
            ],
        )
    };

    let (slot, response) = ui.allocate_exact_size(METER_SIZE, Sense::hover());
    response.on_hover_text(tooltip);
    let bezel = slot.expand2(Vec2::new(0.0, f32::from(PLAYBACK_PADDING) - 2.0));
    let painter = ui.painter_at(bezel);
    painter.rect(
        bezel,
        4,
        bezel_color,
        Stroke::new(1.0_f32, edge),
        StrokeKind::Inside,
    );

    let glass = bezel.shrink(3.0);
    let mut face = Mesh::default();
    for (y, color) in [glass.top(), glass.center().y, glass.bottom()]
        .into_iter()
        .zip(face_colors)
    {
        face.colored_vertex(pos2(glass.left(), y), color);
        face.colored_vertex(pos2(glass.right(), y), color);
    }
    for row in [0, 2] {
        face.add_triangle(row, row + 1, row + 2);
        face.add_triangle(row + 1, row + 3, row + 2);
    }
    painter.add(Shape::mesh(face));

    let pivot = pos2(glass.center().x, glass.bottom() - 4.0);
    let dial = |level: f32, radius: f32| -> Pos2 {
        let angle = (level * 124.0 - 62.0).to_radians();
        pivot
            + Vec2::new(
                glass.width() * 0.43 * angle.sin(),
                -glass.height() * 0.52 * angle.cos(),
            ) * radius
    };
    for (start, end, stroke) in [
        (MIN_DB, -7.0, Stroke::new(1.0_f32, ink)),
        (-7.0, 0.0, Stroke::new(1.6_f32, RED)),
    ] {
        let points = (0..=16)
            .map(|step| dial(scale(lerp(start..=end, step as f32 / 16.0)), 1.0))
            .collect();
        painter.add(Shape::line(points, stroke));
    }
    for db in [
        MIN_DB, -35.0, -30.0, -25.0, -20.0, -15.0, -10.0, -7.0, -4.0, 0.0,
    ] {
        let level = scale(db);
        let stroke = if db >= -7.0 {
            Stroke::new(1.25_f32, RED)
        } else {
            Stroke::new(0.8_f32, ink)
        };
        painter.line_segment([dial(level, 1.0), dial(level, 1.13)], stroke);
    }
    let font = TextStyle::Body.resolve(ui.style());
    for (x, alignment, value) in [
        (glass.left() + 4.0, Align2::LEFT_TOP, "−40"),
        (glass.center().x, Align2::CENTER_TOP, "−20"),
        (glass.right() - 4.0, Align2::RIGHT_TOP, "0"),
    ] {
        painter.text(pos2(x, glass.top()), alignment, value, font.clone(), ink);
    }
    painter.text(
        glass.right_bottom() - Vec2::new(4.0, 0.0),
        Align2::RIGHT_BOTTOM,
        label,
        font,
        ink,
    );
    painter.line_segment([pivot, dial(level, 1.05)], Stroke::new(1.25_f32, ink));
    painter.circle_filled(pivot, 2.25, ink);
    painter.circle_filled(pivot, 1.0, pin);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::appearance::{SystemPalettes, Theme, apply};

    #[test]
    fn stage_receives_kicks_without_drawing_the_player_strip() {
        let ctx = eframe::egui::Context::default();
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let lights = Lights {
            pulse: 1.,
            bpm: 132.,
            ..Default::default()
        };
        feed.report_audio([-8., -16.], lights, Instant::now());
        meters.refresh(&ctx);
        assert_eq!(meters.levels(), [0.8, 0.6]);
        assert_eq!(meters.lights.pulse, 1.);
        assert_eq!(meters.lights.bpm, 132.);
    }

    #[test]
    fn resolves_double_kicks_over_loud_bass_without_retriggering_on_sustain() {
        let mut rhythm = Rhythm::default();
        let mut hits = Vec::new();
        for tick in 0..400 {
            let kick = tick >= 100 && matches!(tick % 50, 0..=4 | 10..=14);
            let bass = if kick { 0.47 } else { 0.40 };
            let pulse = rhythm.update(bass, 0.3).pulse;
            if tick >= 100 && pulse > 0.5 {
                hits.push(tick);
            }
        }
        assert_eq!(hits.len(), 12);
        for (i, tick) in hits.into_iter().enumerate() {
            let onset = 100 + i / 2 * 50 + i % 2 * 10;
            assert!((onset..=onset + 2).contains(&tick));
        }
        assert!((rhythm.lights.bpm - 120.).abs() < 1.);
        for tick in 0..200 {
            let level = 0.4 + 0.012 * (tick as f32 * 0.7).sin();
            assert_eq!(rhythm.update(level, 0.3).pulse, 0.);
        }
    }

    #[test]
    fn only_regular_bass_attacks_set_the_dance_tempo() {
        let mut rhythm = Rhythm::default();
        for _ in 0..30 {
            assert_eq!(rhythm.update(0., 0.8).pulse, 0.);
        }
        for tick in 0..250 {
            let treble = if tick % 13 < 3 { 0.5 } else { 0. };
            let bass = if tick % 50 < 5 { 0.05 } else { 0.004 };
            let lights = rhythm.update(bass, treble);
            assert_eq!(lights.pulse > 0., tick % 50 == 0);
            assert_eq!(lights.kick_bpm, (tick >= 150).then_some(120.));
        }
        for _ in 0..170 {
            let lights = rhythm.update(0.004, 0.8);
            assert_eq!(lights.pulse, 0.);
        }
        assert_eq!(rhythm.lights.kick_bpm, None);
    }

    #[test]
    fn estimates_tempo_from_bass_intervals_and_forgets_it_in_silence() {
        let mut rhythm = Rhythm::default();
        for tick in 0..400 {
            rhythm.update(if tick % 50 == 0 { 0.25 } else { 0.0 }, 0.0);
        }
        assert_eq!(rhythm.lights.bpm, 120.0);
        for _ in 0..200 {
            rhythm.update(0.0, 0.0);
        }
        assert_eq!(rhythm.lights.bpm, 0.0);
    }

    #[test]
    fn fast_kicks_build_drive_and_breaks_release_it() {
        let mut rhythm = Rhythm::default();
        for interval in [90, 43] {
            for i in 0..interval * 12 {
                rhythm.update(if i % interval < 10 { 0.25 } else { 0.001 }, 0.0);
            }
            if interval == 90 {
                assert!(rhythm.lights.drive < 0.1);
            }
        }
        assert!(rhythm.lights.drive > 0.7);
        assert!(rhythm.update(0.25, 0.05).pulse > 0.9);
        for _ in 0..300 {
            rhythm.update(0.0, 0.0);
        }
        assert!(rhythm.lights.drive < 0.02 && rhythm.lights.pulse < 0.01);
    }

    #[test]
    fn meter_faces_follow_theme_brightness_and_keep_visible_red_ticks() {
        let ctx = eframe::egui::Context::default();
        let system = SystemPalettes::default();
        for theme in [
            Theme::Rumby,
            Theme::Nord,
            Theme::GitHubLight,
            Theme::SolarizedLight,
        ] {
            let palette = theme.palette(&system);
            apply(&ctx, palette);
            let output = ctx.run_ui(Default::default(), |ui| {
                ui.horizontal(|ui| VuMeters::default().show(ui));
            });
            let expected_center = if palette.dark {
                Color32::from_rgb(255, 218, 157)
            } else {
                Color32::from_rgb(255, 254, 251)
            };
            let mut faces = 0;
            let mut red_ticks = 0;
            for item in &output.shapes {
                match &item.shape {
                    Shape::Mesh(mesh) => {
                        assert_eq!(mesh.vertices[2].color, expected_center);
                        faces += 1;
                    }
                    Shape::LineSegment { stroke, .. }
                        if stroke.color == Color32::from_rgb(161, 17, 48) =>
                    {
                        assert!(stroke.width > 1.0);
                        red_ticks += 1;
                    }
                    _ => {}
                }
            }
            assert_eq!(faces, 2);
            assert_eq!(red_ticks, 6);
        }
    }

    #[test]
    fn needles_reach_independent_levels_on_the_first_frame_and_settle_after_stop() {
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let start = Instant::now();
        assert_eq!(meters.animate(start), None);
        feed.report([-8.0, -24.0], start);
        assert_eq!(meters.animate(start), Some(STALE_AFTER));
        assert_eq!(meters.levels(), [0.8, 0.4]);
        meters.stop();
        assert_eq!(
            meters.animate(start + Duration::from_millis(150)),
            Some(FRAME_INTERVAL)
        );
        assert!(meters.levels()[0] < 0.08 && meters.levels()[1] < 0.04);
        meters.animate(start + Duration::from_millis(500));
        assert_eq!(meters.animate(start + Duration::from_millis(516)), None);
        assert_eq!(meters.levels(), [0.0; 2]);
    }

    #[test]
    fn short_hits_light_up_with_the_needles_but_fade_more_gently() {
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let mut rhythm = Rhythm::default();
        let start = Instant::now();
        for _ in 0..30 {
            rhythm.update(0.0, 0.0);
        }
        rhythm.update(0.20, 0.0);
        for _ in 0..10 {
            rhythm.update(0.0, 0.0);
        }
        // A second kick inside the tempo detector's cooldown, then silence before paint.
        feed.report_audio([0.0; 2], rhythm.update(0.20, 0.10), start);
        feed.report_audio(
            [-90.0; 2],
            rhythm.update(0.0, 0.0),
            start + Duration::from_millis(10),
        );
        meters.animate(start + FRAME_INTERVAL);
        assert_eq!(meters.levels(), [1.0; 2]);
        assert_eq!([meters.lights.pulse, meters.lights.sparkle], [1.0; 2]);
        meters.animate(start + FRAME_INTERVAL * 2);
        for value in [meters.lights.pulse, meters.lights.sparkle] {
            assert!(value > meters.levels()[0] && value < 1.0);
        }
    }

    #[test]
    fn skyline_rises_immediately_and_falls_slowly_even_when_reports_stop() {
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let start = Instant::now();
        let mut hit = Lights::default();
        hit.spectrum[3] = 1.;
        feed.report_audio([0.; 2], hit, start);
        meters.animate(start);
        assert_eq!(meters.lights.spectrum[3], 1.);

        let quiet = start + Duration::from_millis(210);
        assert_eq!(meters.animate(quiet), Some(FRAME_INTERVAL));
        assert!((0.48..0.52).contains(&meters.lights.spectrum[3]));
        assert!(meters.levels()[0] < 0.05);

        let next = quiet + FRAME_INTERVAL;
        feed.report_audio([0.; 2], hit, next);
        meters.animate(next);
        assert_eq!(meters.lights.spectrum[3], 1.);
        meters.start();
        assert_eq!(meters.lights.spectrum[3], 0.);
    }

    #[test]
    fn peaks_on_either_channel_survive_newer_silence_between_frames() {
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let start = Instant::now();
        assert!(feed.report([-4.0, -90.0], start));
        assert!(!feed.report([-90.0, -12.0], start + Duration::from_millis(10)));
        assert!(!feed.report([-90.0; 2], start + Duration::from_millis(20)));
        assert_eq!(
            meters.animate(start + Duration::from_millis(21)),
            Some(FRAME_INTERVAL)
        );
        assert_eq!(meters.levels(), [0.9, 0.7]);
        assert!(feed.report([-90.0; 2], start + Duration::from_millis(30)));
        meters.animate(start + Duration::from_millis(37));
        assert!(meters.levels()[0] < 0.9 && meters.levels()[1] < 0.7);
    }

    #[test]
    fn stale_peaks_and_reports_from_a_previous_track_are_ignored() {
        let mut meters = VuMeters::default();
        let old_track = meters.start();
        let current = meters.start();
        let start = Instant::now();
        old_track.report([0.0; 2], start + PEAK_MAX_AGE);
        current.report([0.0; 2], start);
        current.report([-90.0; 2], start + PEAK_MAX_AGE);
        assert_eq!(meters.animate(start + PEAK_MAX_AGE), None);
        assert_eq!(meters.levels(), [0.0; 2]);

        current.report([-4.0; 2], start + PEAK_MAX_AGE);
        assert_eq!(meters.animate(start + PEAK_MAX_AGE), Some(STALE_AFTER));
        assert_eq!(
            meters.animate(start + PEAK_MAX_AGE + STALE_AFTER),
            Some(FRAME_INTERVAL)
        );
        assert!(meters.levels()[0] < 0.2);
    }
}
