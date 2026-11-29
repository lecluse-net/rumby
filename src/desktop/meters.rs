use std::time::{Duration, Instant};

use eframe::egui::{
    Align2, Color32, Pos2, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, epaint::Mesh,
    lerp, pos2,
};

use super::appearance::{Palette, palette};
use super::view::PLAYBACK_PADDING;

const MIN_DB: f32 = -40.0;

#[derive(Default)]
pub(super) struct VuMeters {
    target: Option<([f32; 2], Instant)>,
    needles: [f32; 2],
    last_frame: Option<Instant>,
}

impl VuMeters {
    pub fn report(&mut self, levels: [f32; 2]) {
        self.target = Some((levels.map(scale), Instant::now()));
    }

    pub fn levels(&self) -> [f32; 2] {
        self.needles
    }

    pub fn stop(&mut self) {
        self.target = None;
    }

    fn animate(&mut self, now: Instant) -> bool {
        let targets = self
            .target
            .filter(|(_, time)| now.duration_since(*time) < Duration::from_millis(350))
            .map_or([0.0; 2], |(levels, _)| levels);
        let elapsed = self
            .last_frame
            .replace(now)
            .map_or(0.016, |time| now.duration_since(time).as_secs_f32())
            .min(0.1);
        let mut moving = false;
        for (needle, target) in self.needles.iter_mut().zip(targets) {
            let delta = target - *needle;
            if delta.abs() < 0.002 {
                *needle = target;
            } else {
                let damping = if delta > 0.0 { 0.085 } else { 0.23 };
                *needle += delta * (1.0 - (-elapsed / damping).exp());
                moving = true;
            }
        }
        moving
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.animate(Instant::now()) {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        for ((label, tooltip), level) in [
            ("VU G", "Canal gauche · niveau RMS en dBFS"),
            ("VU D", "Canal droit · niveau RMS en dBFS"),
        ]
        .into_iter()
        .zip(self.needles)
        {
            meter(ui, label, tooltip, level);
        }
    }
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

    let size = Vec2::new(108.0, ui.spacing().interact_size.y);
    let (slot, response) = ui.allocate_exact_size(size, Sense::hover());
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
    fn needles_follow_independent_levels_and_settle_after_stop() {
        let mut meters = VuMeters::default();
        meters.report([-8.0, -24.0]);
        let start = meters.target.unwrap().1;
        assert!(meters.animate(start));
        assert!(meters.needles[0] > meters.needles[1] && meters.needles[1] > 0.0);
        let left = meters.needles[0];
        meters.stop();
        assert!(meters.animate(start + Duration::from_millis(80)));
        assert!(meters.needles[0] < left);
        for elapsed in (100..1500).step_by(20) {
            meters.animate(start + Duration::from_millis(elapsed));
        }
        assert_eq!(meters.needles, [0.0; 2]);
    }
}
