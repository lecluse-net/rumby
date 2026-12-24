use super::Rig;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, pos2};
use std::f32::consts::TAU;

const ROWS: usize = 7;
const PATTERN_BEATS: f32 = 8.0 * super::AMBIENCE_HOLD;
const HALF: usize = 13;
// Extra samples at the seams keep the metal dividers thin in perspective.
const STOPS: [f32; 12] = [
    0.0, 0.009, 0.021, 0.055, 0.14, 0.29, 0.5, 0.71, 0.86, 0.945, 0.979, 0.991,
];
const WIDTH: usize = HALF * 2 * STOPS.len() + 1;

fn project(bounds: Rect, x: f32, row: f32) -> Pos2 {
    let v = row / ROWS as f32;
    let distance = 1.0 - 0.65 * v;
    pos2(
        bounds.center().x + bounds.width() * 0.5 * x / (HALF as f32 * distance),
        bounds.top() + bounds.height() * (0.35 * v / distance),
    )
}

#[derive(Clone, Copy)]
struct Panel {
    hue: Color32,
    power: f32,
}

impl Panel {
    fn new(palette: [Color32; 4], col: usize, row: usize, beat: f32, bass: f32) -> Self {
        let x = col.abs_diff(HALF).min(col.abs_diff(HALF - 1));
        let y = row.abs_diff(3);
        // Travelling bands, checkerboard and concentric squares. Crossfade
        // through a full beat rather than flashing the whole floor at once.
        let pattern = |bar: usize| {
            let group = match bar % 3 {
                0 => (x + row) / 2,
                1 => 2 * ((col + row) % 2) + (x / 3 + row / 2) % 2,
                _ => x.max(y),
            };
            let phase = (beat * 0.25 - group as f32 * 0.22) * TAU;
            let pulse = (0.5 + 0.5 * phase.cos()).powi(2);
            let hue = palette[(group + bar) % 4];
            Self {
                hue,
                power: (0.13 + 0.82 * pulse + 0.17 * bass).min(1.0),
            }
        };
        let bar = (beat / PATTERN_BEATS) as usize;
        let mix = (beat % PATTERN_BEATS - (PATTERN_BEATS - 1.)).max(0.0);
        let a = pattern(bar);
        let b = pattern(bar + 1);
        Self {
            hue: a.hue.lerp_to_gamma(b.hue, mix),
            power: egui::lerp(a.power..=b.power, mix),
        }
    }

    fn glass(&self, u: f32, v: f32, reflection: f32) -> Color32 {
        let dx = (u - 0.5).abs() * 2.0;
        let dy = (v - 0.5).abs() * 2.0;
        let edge = dx.max(dy);
        let metal = Color32::from_rgb(10, 11, 19);
        if edge > 0.97 {
            return metal;
        }
        // Light scatters through the opal panel. It falls off towards the
        // frame, with a warmer, nearly white hotspot above the lamp.
        let r2 = dx * dx + dy * dy;
        let diffuser = (1.0 - 0.20 * r2) * (1.0 - 0.32 * edge.powi(8));
        let lamp = (1.0 - 0.85 * r2).max(0.0).powi(3);
        let bright = self.power;
        let color = metal.lerp_to_gamma(self.hue, (bright * 1.35 * diffuser).min(1.0));
        let white = bright * bright * (0.11 + 0.56 * lamp) + reflection;
        color.lerp_to_gamma(Color32::WHITE, white.min(1.0))
    }
}

impl Rig<'_> {
    pub(super) fn floor(&self, mesh: &mut Mesh, gain: f32) {
        let palette = self.show.style.palette();
        let phase = self.show.motion * 0.72;
        let sheen = 0.54 + 0.21 * phase.sin();
        let base = mesh.vertices.len() as u32;
        // A single coplanar grid spans the full width. Every adjacent pair
        // shares its edge vertices, including the center and the far rows.
        let panels = std::array::from_fn::<_, { ROWS + 1 }, _>(|row| {
            std::array::from_fn::<_, { HALF * 2 + 1 }, _>(|col| {
                Panel::new(palette, col, row, self.show.beats, self.lights.pulse)
            })
        });
        for iy in 0..=ROWS * STOPS.len() {
            let row = iy / STOPS.len();
            let v = STOPS[iy % STOPS.len()];
            let y = row as f32 + v;
            for ix in 0..WIDTH {
                let col = ix / STOPS.len();
                let u = STOPS[ix % STOPS.len()];
                let x = col as f32 - HALF as f32 + u;
                let point = project(self.floor, x, y);
                let d = (point.x - self.center.x) / self.axes.x;
                let reflection = (d.abs() - sheen + 0.08 * d - 0.015 * y) / 0.085;
                let glint = 0.18 * (-reflection * reflection).exp();
                let color = panels[row][col].glass(u, v, glint);
                mesh.colored_vertex(point, color.gamma_multiply(gain));
                if ix > 0 && iy > 0 {
                    let i = base + (iy * WIDTH + ix) as u32;
                    let top = i - WIDTH as u32;
                    mesh.add_triangle(top - 1, top, i);
                    mesh.add_triangle(top - 1, i, i - 1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floor_holds_its_pattern_for_six_four_beat_waves() {
        let panel = |beat| Panel::new(super::super::Style::default().palette(), 0, 0, beat, 0.);
        let first = panel(0.);
        assert_ne!(first.power, panel(1.).power);
        for beat in [4., 8., 12., 16., 20.] {
            let repeat = panel(beat);
            assert_eq!(repeat.hue, first.hue);
            assert!((repeat.power - first.power).abs() < 0.0001);
        }
        assert_eq!(panel(23.).hue, first.hue);
        assert_ne!(panel(24.).hue, first.hue);
    }

    #[test]
    fn floor_has_shared_seams_and_no_overlapping_rows() {
        for size in [egui::vec2(790.0, 163.0), egui::vec2(3840.0, 720.0)] {
            let floor = Rect::from_min_size(pos2(20.0, 60.0), size);
            let mut last = floor.top() - 1.0;
            for step in 0..=ROWS * STOPS.len() {
                let row = (step / STOPS.len()) as f32 + STOPS[step % STOPS.len()];
                let p = project(floor, 0.0, row);
                assert!(p.y > last && p.x == floor.center().x);
                assert!(project(floor, -(HALF as f32), row).x <= floor.left());
                assert!(project(floor, HALF as f32, row).x >= floor.right());
                last = p.y;
            }
            assert!((last - floor.bottom()).abs() < 0.001);
        }
    }
}
