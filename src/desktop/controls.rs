use eframe::egui::{self, Button, Color32, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, pos2};

use super::appearance::palette;
use super::view::PLAYBACK_PADDING;

pub enum Icon {
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Shuffle,
    Repeat(bool),
}

pub enum IconButtonStyle {
    Framed,
    Plain,
    Primary,
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    active: bool,
    style: IconButtonStyle,
) -> Response {
    let colors = palette(ui);
    let size = ui.spacing().interact_size.y.max(32.0);
    let primary = matches!(style, IconButtonStyle::Primary);
    let framed = matches!(style, IconButtonStyle::Framed);
    let button = Button::new("")
        .min_size(Vec2::splat(size))
        .frame(framed)
        .selected(framed && active);
    let response = ui.add_enabled(enabled, button).on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let center = response.rect.center();
    if !framed {
        let fill = if primary && enabled {
            colors.accent
        } else if response.hovered() || response.is_pointer_button_down_on() {
            ui.visuals().widgets.hovered.bg_fill
        } else if primary {
            ui.visuals().widgets.inactive.bg_fill
        } else {
            Color32::TRANSPARENT
        };
        let focus = if response.has_focus() {
            Stroke::new(1.0_f32, ui.visuals().selection.stroke.color)
        } else {
            Stroke::NONE
        };
        ui.painter().circle(center, size / 2.0, fill, focus);
    }
    let foreground = if !enabled {
        ui.visuals().weak_text_color()
    } else if primary {
        colors.on_accent
    } else if active {
        colors.highlight
    } else {
        ui.visuals().text_color()
    };
    draw(ui, icon, center, foreground);
    response
}

pub fn seek_slider(
    ui: &mut Ui,
    width: f32,
    position: &mut f64,
    duration: f64,
    enabled: bool,
    peaks: &[f32],
) -> Response {
    const THUMB_ASPECT: f32 = 0.5;
    const RAIL_RADIUS: f32 = 1.0;
    let colors = palette(ui);
    let limit = if enabled { duration } else { 1.0 };
    let response = ui
        .scope(|ui| {
            // Keep egui's pointer and keyboard handling, with a painted waveform and rail.
            ui.set_opacity(0.0);
            ui.spacing_mut().slider_width = width;
            ui.add_enabled(
                enabled,
                egui::Slider::new(position, 0.0..=limit)
                    .handle_shape(egui::style::HandleShape::Rect {
                        aspect_ratio: THUMB_ASPECT,
                    })
                    .show_value(false)
                    .smart_aim(false),
            )
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::slider(enabled, *position, "Position de lecture"));

    let rect = response.rect;
    // egui insets the slider's value range by the horizontal half-width of its handle.
    let radius = (rect.height() / 2.5 * THUMB_ASPECT).min(rect.width() / 2.0);
    let range = rect.x_range().shrink(radius);
    let y = rect.center().y;
    let wave_bounds = rect.expand2(Vec2::new(0.0, f32::from(PLAYBACK_PADDING) - 2.0));
    let painter = ui.painter_at(wave_bounds);
    if enabled {
        paint_waveform(
            &painter,
            range,
            wave_bounds.y_range(),
            peaks,
            colors.waveform,
        );
    }
    let rail = Rect::from_min_max(
        pos2(range.min, y - RAIL_RADIUS),
        pos2(range.max, y + RAIL_RADIUS),
    );
    painter.rect_filled(rail, RAIL_RADIUS, colors.rail);

    let fraction = if enabled {
        (*position / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let thumb_x = egui::lerp(range, fraction);
    if fraction > 0.0 {
        let played = Rect::from_min_max(rail.min, pos2(thumb_x, rail.bottom()));
        painter.rect_filled(played, RAIL_RADIUS, colors.accent);
    }
    let focus = if response.has_focus() {
        ui.visuals().selection.stroke
    } else {
        Stroke::NONE
    };
    painter.circle(
        pos2(thumb_x, y),
        radius,
        if enabled { colors.accent } else { colors.rail },
        focus,
    );
    response
}

fn paint_waveform(
    painter: &egui::Painter,
    x_range: egui::Rangef,
    y_range: egui::Rangef,
    peaks: &[f32],
    color: Color32,
) {
    let columns = ((x_range.span() / 2.5) as usize).min(peaks.len());
    let stroke = Stroke::new(1.0_f32, color);
    let y = y_range.center();
    let max_amplitude = (y_range.span() - stroke.width) / 2.0;
    for column in 0..columns {
        let start = column * peaks.len() / columns;
        let end = (column + 1) * peaks.len() / columns;
        let peak = peaks[start..end].iter().copied().fold(0.0, f32::max);
        let amplitude = max_amplitude * peak;
        if amplitude > 0.0 {
            let x = egui::lerp(x_range, (column as f32 + 0.5) / columns as f32);
            painter.line_segment([pos2(x, y - amplitude), pos2(x, y + amplitude)], stroke);
        }
    }
}

fn draw(ui: &Ui, icon: Icon, center: Pos2, color: Color32) {
    let paint = ui.painter();
    let point = |x, y| center + Vec2::new(x, y);
    let stroke = Stroke::new(1.6_f32, color);
    let triangle = |direction: f32, offset: f32| {
        paint.add(Shape::convex_polygon(
            vec![
                point(offset - 5.0 * direction, -6.0),
                point(offset + 6.0 * direction, 0.0),
                point(offset - 5.0 * direction, 6.0),
            ],
            color,
            Stroke::NONE,
        ));
    };
    let line = |from: (f32, f32), to: (f32, f32)| {
        paint.line_segment([point(from.0, from.1), point(to.0, to.1)], stroke);
    };
    match icon {
        Icon::Play => triangle(1.0, 0.0),
        Icon::Previous | Icon::Next => {
            let dir = if matches!(icon, Icon::Previous) {
                -1.0
            } else {
                1.0
            };
            triangle(dir, -dir);
            line((7.0 * dir, -6.0), (7.0 * dir, 6.0));
        }
        Icon::Pause => {
            for x in [-3.0, 3.0] {
                paint.rect_filled(
                    Rect::from_center_size(point(x, 0.0), Vec2::new(3.0, 12.0)),
                    0.5,
                    color,
                );
            }
        }
        Icon::Stop => {
            paint.rect_filled(
                Rect::from_center_size(center, Vec2::splat(10.0)),
                1.0,
                color,
            );
        }
        Icon::Shuffle => {
            for sign in [-1.0, 1.0] {
                line((-8.0, -5.0 * sign), (-4.0, -5.0 * sign));
                line((-4.0, -5.0 * sign), (4.0, 5.0 * sign));
                line((4.0, 5.0 * sign), (8.0, 5.0 * sign));
                line((8.0, 5.0 * sign), (5.0, 2.0 * sign));
                line((8.0, 5.0 * sign), (5.0, 8.0 * sign));
            }
        }
        Icon::Repeat(one) => {
            for sign in [-1.0, 1.0] {
                line((-7.0 * sign, -4.0 * sign), (-7.0 * sign, -6.0 * sign));
                line((-7.0 * sign, -6.0 * sign), (7.0 * sign, -6.0 * sign));
                line((7.0 * sign, -6.0 * sign), (4.0 * sign, -8.0 * sign));
                line((7.0 * sign, -6.0 * sign), (4.0 * sign, -4.0 * sign));
            }
            if one {
                paint.text(
                    pos2(center.x, center.y),
                    egui::Align2::CENTER_CENTER,
                    "1",
                    egui::TextStyle::Body.resolve(ui.style()),
                    color,
                );
            }
        }
    }
}
