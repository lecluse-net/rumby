//! Suspended mirror ball. Each tile reflects a different patch of the room.
use super::{beam, halo, line};
use eframe::egui::{Color32, Mesh, Rect, vec2};
use std::f32::consts::{PI, TAU};

const BLUE: Color32 = Color32::from_rgb(67, 110, 255);
const PINK: Color32 = Color32::from_rgb(255, 20, 188);

pub(super) fn paint(mesh: &mut Mesh, sky: Rect, beats: f32, pulse: f32, gain: f32) {
    if gain <= 0. {
        return;
    }
    let start = mesh.vertices.len();
    let r = sky.height().min(sky.width() * 0.5) * 0.285;
    let center = sky.center_top() + vec2(0., r * 1.32);
    let spin = TAU * (beats / 48.).fract();
    line(
        mesh,
        sky.center_top(),
        center,
        (r * 0.006).max(0.55),
        Color32::GRAY,
    );
    mesh.add_colored_rect(
        Rect::from_center_size(center - vec2(0., r), vec2(0.12, 0.075) * r),
        Color32::LIGHT_GRAY,
    );

    // Reflected beams sweep twice as fast as the turning mirrors.
    for i in 0..36 {
        let angle = TAU * i as f32 / 36. + spin * 2.;
        let ray = vec2(angle.cos(), angle.sin());
        let tint = BLUE.lerp_to_gamma(PINK, (ray.y + 1.) * 0.5).additive();
        let phase = angle * 5. + spin * 2.;
        let light = (0.5 + 0.5 * phase.cos()).powi(4);
        let tip = center + ray * r * (2.8 + 1.2 * light);
        beam(
            mesh,
            center + ray * (0.85 * r),
            tip,
            r * 0.19,
            tint.gamma_multiply(0.09 + light * (0.32 + pulse * 0.14)),
        );
        halo(
            mesh,
            center + ray * r * (1.8 + 0.5 * phase.sin()),
            r * 0.06,
            tint.gamma_multiply(light * 0.8),
        );
    }
    // Continuous silver backing visible in the fine seams and at the limb.
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, Color32::from_rgb(100, 92, 130));
    for i in 0..=96 {
        let a = TAU * i as f32 / 96.;
        let edge = BLUE
            .lerp_to_gamma(PINK, 0.5 + 0.5 * a.sin())
            .lerp_to_gamma(Color32::WHITE, 0.53);
        mesh.colored_vertex(center + vec2(a.cos(), a.sin()) * r, edge);
        if i > 0 {
            mesh.add_triangle(base, base + i, base + i + 1);
        }
    }

    // Tilt the axis towards the viewer so the rows curve around the globe.
    let (sin, cos) = 0.18_f32.sin_cos();
    let normal = |lat: f32, lon: f32| {
        let (y, radius) = lat.sin_cos();
        let (x, z) = lon.sin_cos();
        (
            vec2(radius * x, y * cos + radius * z * sin),
            radius * z * cos - y * sin,
        )
    };
    let rows = (r * 0.36).round().clamp(14., 40.) as usize;
    let step = PI / rows as f32;
    for row in 0..rows {
        let lat = (row as f32 + 0.5) * step - PI * 0.5;
        let cols = (2. * rows as f32 * lat.cos()).round() as usize;
        let pitch = TAU / cols as f32;
        for col in 0..cols {
            let lon = spin + col as f32 * pitch;
            let (n, z) = normal(lat, lon);
            if z <= 0. {
                continue;
            }
            // Reflection of the view vector about the tile normal.
            let reflected = n * (2. * z);
            let depth = 2. * z * z - 1.;
            let seed = (row as f32 * 73.1 + col as f32 * 41.7).sin();
            let tint = BLUE.lerp_to_gamma(PINK, (0.34 + 1.3 * reflected.y).clamp(0., 1.));
            let panel = (reflected.x * 9. + depth * 4. + seed * 0.35).cos();
            let level = 0.34 + 0.15 * seed + 0.12 * panel + 0.38 * (1. - z) + 0.24 * n.x;
            let mut color = Color32::from_rgb(10, 9, 29).lerp_to_gamma(tint, level.clamp(0., 1.));
            let mut shine = 0_f32;
            for lamp in [vec2(0.43, 0.32), vec2(-0.49, -0.29), vec2(0.63, -0.49)] {
                let d = (n - lamp).length_sq();
                shine += 1. / (1. + 48. * d);
            }
            color = color.lerp_to_gamma(
                Color32::WHITE,
                (shine * 1.22 + 0.14 * level + 0.4 * (1. - z).powi(4)).clamp(0., 1.),
            );
            let i = mesh.vertices.len() as u32;
            for (dx, dy) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                let (p, _) = normal(lat + dy * step * 0.46, lon + dx * pitch * 0.46);
                mesh.colored_vertex(center + p * r, color);
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
            if shine > 0.86 {
                halo(
                    mesh,
                    center + n * r,
                    r * 0.23,
                    Color32::WHITE
                        .additive()
                        .gamma_multiply((shine - 0.86) * 2.),
                );
            }
        }
    }
    for v in &mut mesh.vertices[start..] {
        v.color = v.color.gamma_multiply(gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    #[test]
    fn mirrors_rotate_and_leave_the_stage_clear_for_flights() {
        for height in [140., 600., 1300.] {
            let sky = Rect::from_min_size(Pos2::ZERO, vec2(height * 3., height));
            let render = |beat, gain| {
                let mut mesh = Mesh::default();
                paint(&mut mesh, sky, beat, 0.5, gain);
                assert!(mesh.is_valid() && mesh.vertices.iter().all(|v| v.pos.is_finite()));
                mesh
            };
            let initial = render(0., 1.);
            assert!(initial.vertices.len() < 16000);
            assert!(initial.vertices != render(1., 1.).vertices);
            assert!(render(0., 0.).is_empty());
        }
    }
}
