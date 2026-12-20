use crate::desktop::i18n::tr;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Context, Rect, Stroke, Ui, Vec2};
use serde::{Deserialize, Serialize};

pub(super) fn install_fonts(ctx: &Context) {
    // Hack ships with egui and covers arrows and status marks missing from Ubuntu Light.
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("Hack".into());
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Theme {
    Artwork,
    SystemDark,
    SystemLight,
    SolarizedDark,
    SolarizedLight,
    Nord,
    Dracula,
    GruvboxDark,
    GruvboxLight,
    CatppuccinMocha,
    CatppuccinLatte,
    TokyoNight,
    OneDark,
    RosePineDawn,
    GitHubLight,
    FlexokiLight,
    #[default]
    #[serde(other)]
    Rumby,
}

impl Theme {
    pub const ALL: [Self; 17] = [
        Self::Artwork,
        Self::Rumby,
        Self::SystemDark,
        Self::SystemLight,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::Nord,
        Self::Dracula,
        Self::GruvboxDark,
        Self::GruvboxLight,
        Self::CatppuccinMocha,
        Self::CatppuccinLatte,
        Self::TokyoNight,
        Self::OneDark,
        Self::RosePineDawn,
        Self::GitHubLight,
        Self::FlexokiLight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Artwork => tr("Couleurs de la pochette"),
            Self::Rumby => "Rumby",
            Self::SystemDark => tr("Sombre système"),
            Self::SystemLight => tr("Clair système"),
            Self::SolarizedDark => tr("Solarized sombre"),
            Self::SolarizedLight => tr("Solarized clair"),
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::GruvboxDark => tr("Gruvbox sombre"),
            Self::GruvboxLight => tr("Gruvbox clair"),
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::TokyoNight => "Tokyo Night",
            Self::OneDark => "One Dark",
            Self::RosePineDawn => "Rosé Pine Dawn",
            Self::GitHubLight => tr("GitHub clair"),
            Self::FlexokiLight => tr("Flexoki clair"),
        }
    }

    pub fn palette(self, system: &SystemPalettes) -> Palette {
        // Background, panel, control, text, muted, accent, link, warning.
        let (dark, colors) = match self {
            Self::Artwork => return system.artwork,
            Self::Rumby => return Palette::RUMBY,
            Self::SystemDark => return system.dark,
            Self::SystemLight => return system.light,
            Self::SolarizedDark => (
                true,
                [
                    0x002b36, 0x073642, 0x174553, 0xeee8d5, 0x93a1a1, 0x2aa198, 0x268bd2, 0xcb9f27,
                ],
            ),
            Self::SolarizedLight => (
                false,
                [
                    0xfdf6e3, 0xeee8d5, 0xe4ddca, 0x40515a, 0x526268, 0x25786f, 0x17669a, 0xa23a24,
                ],
            ),
            Self::Nord => (
                true,
                [
                    0x2e3440, 0x3b4252, 0x434c5e, 0xeceff4, 0xd8dee9, 0x88c0d0, 0x8fbcbb, 0xebcb8b,
                ],
            ),
            Self::Dracula => (
                true,
                [
                    0x282a36, 0x21222c, 0x44475a, 0xf8f8f2, 0xc5c5dc, 0xff79c6, 0xbd93f9, 0xffb86c,
                ],
            ),
            Self::GruvboxDark => (
                true,
                [
                    0x282828, 0x32302f, 0x3c3836, 0xebdbb2, 0xbdae93, 0xfabd2f, 0x8ec07c, 0xfe8019,
                ],
            ),
            Self::GruvboxLight => (
                false,
                [
                    0xfbf1c7, 0xf2e5bc, 0xebdbb2, 0x3c3836, 0x665c54, 0x8f3f0b, 0x076678, 0x9d0006,
                ],
            ),
            Self::CatppuccinMocha => (
                true,
                [
                    0x1e1e2e, 0x181825, 0x313244, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x89b4fa, 0xfab387,
                ],
            ),
            Self::CatppuccinLatte => (
                false,
                [
                    0xeff1f5, 0xe6e9ef, 0xdce0e8, 0x4c4f69, 0x5c5f77, 0x8839ef, 0x1e66f5, 0xa54200,
                ],
            ),
            Self::TokyoNight => (
                true,
                [
                    0x1a1b26, 0x16161e, 0x292e42, 0xc0caf5, 0xa9b1d6, 0x7aa2f7, 0x7dcfff, 0xe0af68,
                ],
            ),
            Self::OneDark => (
                true,
                [
                    0x282c34, 0x21252b, 0x353b45, 0xd7dae0, 0xabb2bf, 0x61afef, 0xc678dd, 0xe5c07b,
                ],
            ),
            Self::RosePineDawn => (
                false,
                [
                    0xfaf4ed, 0xfffaf3, 0xf2e9e1, 0x575279, 0x6e6a86, 0x907aa9, 0x286983, 0x9b4d2a,
                ],
            ),
            Self::GitHubLight => (
                false,
                [
                    0xffffff, 0xf6f8fa, 0xeaeef2, 0x1f2328, 0x59636e, 0x0969da, 0x0550ae, 0x9a6700,
                ],
            ),
            Self::FlexokiLight => (
                false,
                [
                    0xfffcf0, 0xf2f0e5, 0xe6e4d9, 0x100f0f, 0x6f6e69, 0x205ea6, 0x24837b, 0xaf3029,
                ],
            ),
        };
        Palette::from_colors(dark, colors.map(rgb))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Palette {
    pub dark: bool,
    pub background: Color32,
    pub panel: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub selection: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub highlight: Color32,
    pub link: Color32,
    pub warning: Color32,
    pub rail: Color32,
    pub waveform: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn luminance(color: Color32) -> f32 {
    let [red, green, blue, _] = egui::Rgba::from(color).to_array();
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let a = luminance(a) + 0.05;
    let b = luminance(b) + 0.05;
    a.max(b) / a.min(b)
}

fn readable(color: Color32, text: Color32, background: Color32) -> Color32 {
    for fraction in [0.0, 0.2, 0.4, 0.6, 0.8] {
        let candidate = color.lerp_to_gamma(text, fraction);
        if contrast(candidate, background) >= 4.5 {
            return candidate;
        }
    }
    text
}

impl Palette {
    fn dark_variant(self) -> Self {
        if self.dark {
            return self;
        }
        let tint = |base: u32, amount| rgb(base).lerp_to_gamma(self.accent, amount);
        Self::from_colors(
            true,
            [
                tint(0x090a10, 0.06),
                tint(0x101117, 0.10),
                tint(0x24252b, 0.16),
                rgb(0xfafafa),
                rgb(0xbfc2cb),
                self.accent.lerp_to_gamma(Color32::WHITE, 0.38),
                self.link,
                self.warning,
            ],
        )
    }

    pub const RUMBY: Self = Self {
        dark: true,
        background: rgb(0x16101e),
        panel: rgb(0x1f1729),
        control: rgb(0x312441),
        hover: rgb(0x422f55),
        selection: rgb(0x4f3269),
        border: rgb(0x5e4676),
        text: rgb(0xf7eefb),
        muted: rgb(0xbcabca),
        accent: rgb(0xffb950),
        on_accent: rgb(0x16101e),
        highlight: rgb(0xffb950),
        link: rgb(0xc9a7f7),
        warning: rgb(0xffaf99),
        rail: rgb(0x69537a),
        waveform: rgb(0x634b6c),
    };

    fn from_colors(
        dark: bool,
        [
            background,
            panel,
            control,
            text,
            muted,
            accent,
            link,
            warning,
        ]: [Color32; 8],
    ) -> Self {
        let selection = background.lerp_to_gamma(accent, if dark { 0.23 } else { 0.18 });
        let highlight = readable(accent, text, selection);
        let on_accent = if contrast(text, accent) >= 4.5 {
            text
        } else if contrast(background, accent) >= 4.5 {
            background
        } else if contrast(Color32::BLACK, accent) > contrast(Color32::WHITE, accent) {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        Self {
            dark,
            background,
            panel,
            control,
            selection,
            text,
            accent,
            on_accent,
            highlight,
            hover: control.lerp_to_gamma(accent, 0.17),
            border: control.lerp_to_gamma(muted, 0.42),
            muted: readable(muted, text, panel),
            link: readable(link, text, selection),
            warning: readable(warning, text, panel),
            rail: panel.lerp_to_gamma(muted, 0.50),
            waveform: panel.lerp_to_gamma(muted, 0.42),
        }
    }
}

// Prefer a dominant saturated colour over black borders or white lettering.
pub(super) fn artwork_palette(image: &egui::ColorImage) -> Palette {
    let mut bins = [[0u32; 4]; 512];
    for pixel in image
        .pixels
        .iter()
        .step_by(image.pixels.len().div_ceil(4096).max(1))
    {
        let [r, g, b, a] = pixel.to_array();
        if a < 200 {
            continue;
        }
        let weight = u32::from(r.max(g).max(b) - r.min(g).min(b));
        let bin =
            &mut bins[usize::from(r >> 5) * 64 + usize::from(g >> 5) * 8 + usize::from(b >> 5)];
        for (sum, c) in bin.iter_mut().zip([r, g, b, 1]) {
            *sum += u32::from(c) * weight
        }
    }
    let [r, g, b, n] = bins.into_iter().max_by_key(|v| v[3]).unwrap();
    if n == 0 {
        return Palette::RUMBY;
    }
    let tone = Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8);
    let tint = |strength| rgb(0x101116).lerp_to_gamma(tone, strength);
    let accent = tone.lerp_to_gamma(Color32::WHITE, 0.36);
    Palette::from_colors(
        true,
        [
            tint(0.10),
            tint(0.16),
            tint(0.25),
            rgb(0xfafafa),
            rgb(0xbfc4ce),
            accent,
            accent,
            rgb(0xffcc88),
        ],
    )
}

pub(super) fn palette(ui: &Ui) -> Palette {
    ui.ctx()
        .data(|data| data.get_temp(egui::Id::new(("rumby-palette", ui.visuals().dark_mode))))
        .unwrap_or(Palette::RUMBY)
}

pub(super) fn apply(ctx: &Context, colors: Palette) {
    // Karaoke uses the dark style locally, even when the player is light.
    if !colors.dark {
        install_style(ctx, colors.dark_variant());
    }
    ctx.set_theme(install_style(ctx, colors));
    ctx.request_repaint();
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

fn install_style(ctx: &Context, colors: Palette) -> egui::Theme {
    let theme = if colors.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    let mut style = egui::Style::default();
    #[cfg(debug_assertions)]
    {
        // Virtual rows legitimately reuse the same screen rectangle.
        style.debug.warn_if_rect_changes_id = false;
    }
    for font in style.text_styles.values_mut() {
        font.size = 14.0;
    }
    style.spacing.item_spacing = Vec2::new(6.0, 3.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    let visuals = if colors.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    style.visuals = egui::Visuals {
        override_text_color: Some(colors.text),
        panel_fill: colors.background,
        window_fill: colors.panel,
        extreme_bg_color: colors.background,
        faint_bg_color: colors.control,
        hyperlink_color: colors.link,
        warn_fg_color: colors.warning,
        error_fg_color: colors.warning,
        selection: egui::style::Selection {
            bg_fill: colors.selection,
            stroke: Stroke::new(1.0_f32, colors.link),
        },
        ..visuals
    };
    let widgets = &mut style.visuals.widgets;
    widgets.inactive.bg_fill = colors.control;
    widgets.hovered.bg_fill = colors.hover;
    widgets.active.bg_fill = colors.selection;
    widgets.open.bg_fill = colors.control;
    if colors != Palette::RUMBY {
        style.visuals.weak_text_color = Some(colors.muted);
        style.visuals.window_stroke.color = colors.border;
        widgets.noninteractive.bg_fill = colors.panel;
        widgets.noninteractive.weak_bg_fill = colors.panel;
        widgets.inactive.weak_bg_fill = colors.control;
        widgets.hovered.weak_bg_fill = colors.hover;
        widgets.active.weak_bg_fill = colors.selection;
        widgets.open.weak_bg_fill = colors.control;
        for widget in [
            &mut widgets.noninteractive,
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.fg_stroke.color = colors.text;
            widget.bg_stroke.color = colors.border;
        }
    }
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(("rumby-palette", colors.dark)), colors));
    ctx.set_style_of(theme, style);
    theme
}

pub(super) struct SystemPalettes {
    pub artwork: Palette,
    dark: Palette,
    light: Palette,
}

impl Default for SystemPalettes {
    fn default() -> Self {
        // Default Qt/KDE Breeze colours, also used when KDE files are unavailable.
        Self {
            artwork: Palette::RUMBY,
            dark: Palette::from_colors(
                true,
                [
                    0x141618, 0x202326, 0x292c30, 0xfcfcfc, 0xa1a9b1, 0x3daee9, 0x1d99f3, 0xda4453,
                ]
                .map(rgb),
            ),
            light: Palette::from_colors(
                false,
                [
                    0xffffff, 0xeff0f1, 0xfcfcfc, 0x232629, 0x707d8a, 0x3daee9, 0x2980b9, 0xda4453,
                ]
                .map(rgb),
            ),
        }
    }
}

impl SystemPalettes {
    pub fn load() -> Self {
        let data = xdg_dirs(
            "XDG_DATA_HOME",
            ".local/share",
            "XDG_DATA_DIRS",
            "/usr/local/share:/usr/share",
        );
        let config = xdg_dirs("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg");
        let system = Self::default();
        let breeze = |name, fallback| {
            read_scheme(&data, name).map_or(fallback, |text| Self::from_qt(&[&text], fallback))
        };
        let mut system = Self {
            artwork: system.artwork,
            dark: breeze("BreezeDark", system.dark),
            light: breeze("BreezeLight", system.light),
        };
        let globals: Vec<_> = config
            .iter()
            .filter_map(|path| fs::read_to_string(path.join("kdeglobals")).ok())
            .collect();
        let mut sources: Vec<_> = globals.iter().map(String::as_str).collect();
        let scheme =
            setting(&sources, "General", "ColorScheme").and_then(|name| read_scheme(&data, name));
        sources.extend(scheme.as_deref());
        system.apply_qt_preferences(&sources);
        system
    }

    fn apply_qt_preferences(&mut self, sources: &[&str]) {
        if let Some(window) = qt_color(sources, "Window", "BackgroundNormal")
            .or_else(|| qt_color(sources, "View", "BackgroundNormal"))
        {
            let active = if luminance(window) < 0.35 {
                &mut self.dark
            } else {
                &mut self.light
            };
            *active = Self::from_qt(sources, *active);
        }
    }

    fn from_qt(sources: &[&str], fallback: Palette) -> Palette {
        let get = |group, role, default| qt_color(sources, group, role).unwrap_or(default);
        Self::make_qt_palette(
            fallback.dark,
            [
                get("View", "BackgroundNormal", fallback.background),
                get("Window", "BackgroundNormal", fallback.panel),
                get("Button", "BackgroundNormal", fallback.control),
                get("View", "ForegroundNormal", fallback.text),
                get("View", "ForegroundInactive", fallback.muted),
                get("Selection", "BackgroundNormal", fallback.accent),
                get("View", "ForegroundLink", fallback.link),
                get("View", "ForegroundNegative", fallback.warning),
            ],
            qt_color(sources, "Selection", "BackgroundAlternate"),
        )
    }

    fn make_qt_palette(dark: bool, colors: [Color32; 8], alternate: Option<Color32>) -> Palette {
        let mut palette = Palette::from_colors(dark, colors);
        if let Some(selection) = alternate.filter(|&color| contrast(color, palette.text) >= 4.5) {
            palette.selection = selection;
            palette.highlight = readable(palette.accent, palette.text, selection);
            palette.link = readable(colors[6], palette.text, selection);
        }
        palette
    }
}

fn xdg_dirs(
    home_key: &str,
    home_default: &str,
    dirs_key: &str,
    dirs_default: &str,
) -> Vec<PathBuf> {
    let home = env::var_os(home_key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(home_default)));
    home.into_iter()
        .chain(
            env::split_paths(
                &env::var_os(dirs_key)
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| dirs_default.into()),
            )
            .filter(|path| path.is_absolute()),
        )
        .collect()
}

fn read_scheme(dirs: &[PathBuf], name: &str) -> Option<String> {
    let name = Path::new(name);
    if name.file_name()? != name.as_os_str() {
        return None;
    }
    dirs.iter().find_map(|dir| {
        fs::read_to_string(
            dir.join("color-schemes")
                .join(format!("{}.colors", name.to_str()?)),
        )
        .ok()
    })
}

fn setting<'a>(sources: &[&'a str], group: &str, key: &str) -> Option<&'a str> {
    sources.iter().find_map(|source| {
        let mut section = "";
        for line in source.lines().map(str::trim) {
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                section = name;
            } else if section == group
                && let Some((candidate, value)) = line.split_once('=')
                && candidate.trim() == key
            {
                return Some(value.trim());
            }
        }
        None
    })
}

fn qt_color(sources: &[&str], group: &str, key: &str) -> Option<Color32> {
    let mut parts = setting(sources, &format!("Colors:{group}"), key)?.split(',');
    let mut next = || parts.next()?.trim().parse::<u8>().ok();
    Some(Color32::from_rgb(next()?, next()?, next()?))
}

pub(super) fn gallery(ui: &mut Ui, current: Theme, system: &SystemPalettes) -> Option<Theme> {
    let width = ui.available_width();
    let spacing = ui.spacing().item_spacing.x;
    let columns = (((width + spacing) / (137.0 + spacing)).floor() as usize).clamp(1, 5);
    let card_width = (width - (columns - 1) as f32 * spacing) / columns as f32;
    let mut chosen = None;
    for themes in Theme::ALL.chunks(columns) {
        ui.horizontal(|ui| {
            for &theme in themes {
                if ui
                    .push_id(theme, |ui| {
                        theme_card(
                            ui,
                            theme,
                            theme.palette(system),
                            theme == current,
                            card_width,
                        )
                    })
                    .inner
                    .clicked()
                {
                    chosen = Some(theme);
                }
            }
        });
        ui.add_space(4.0);
    }
    chosen
}

fn theme_card(
    ui: &mut Ui,
    theme: Theme,
    colors: Palette,
    selected: bool,
    width: f32,
) -> egui::Response {
    let height = if width < 160. { 76. } else { 92. };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    let chrome = palette(ui);
    let painter = ui.painter_at(rect);
    let fill = if response.hovered() {
        chrome.hover
    } else {
        chrome.panel
    };
    let stroke = if selected || response.has_focus() {
        Stroke::new(2.0_f32, chrome.link)
    } else {
        Stroke::new(1.0_f32, chrome.border)
    };
    painter.rect(rect, 7.0, fill, stroke, egui::StrokeKind::Inside);
    let preview = Rect::from_min_size(
        rect.min + egui::vec2(7.0, 7.0),
        egui::vec2(width - 14.0, height - 33.),
    );
    paint_preview(&painter, preview, colors);
    painter.text(
        egui::pos2(rect.center().x, preview.bottom() + 12.0),
        egui::Align2::CENTER_CENTER,
        theme.label(),
        egui::TextStyle::Button.resolve(ui.style()),
        if selected { chrome.link } else { chrome.text },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            theme.label(),
        )
    });
    response
        .on_hover_text(theme.label())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_preview(paint: &egui::Painter, rect: Rect, colors: Palette) {
    paint.rect_filled(rect, 4.0, colors.background);
    let block = |x: f32, y: f32, width: f32, height: f32| {
        Rect::from_min_size(
            rect.min + egui::vec2(rect.width() * x, y * rect.height() / 59.),
            egui::vec2(rect.width() * width, height * rect.height() / 59.),
        )
    };
    paint.rect_filled(block(0.0, 0.0, 1.0, 9.0), 2.0, colors.panel);
    paint.rect_filled(block(0.0, 10.0, 0.22, 37.0), 0.0, colors.panel);
    paint.rect_filled(block(0.76, 10.0, 0.24, 37.0), 0.0, colors.panel);
    paint.rect_filled(block(0.79, 14.0, 0.18, 20.0), 2.0, colors.control);
    paint.circle_filled(block(0.79, 14.0, 0.18, 20.0).center(), 4.0, colors.accent);
    for (index, y) in [14.0, 24.0, 34.0].into_iter().enumerate() {
        paint.rect_filled(block(0.04, y + 3.0, 0.12, 2.0), 1.0, colors.muted);
        paint.rect_filled(
            block(0.25, y, 0.48, 8.0),
            2.0,
            if index == 1 {
                colors.selection
            } else {
                colors.control
            },
        );
        paint.rect_filled(block(0.29, y + 3.0, 0.20, 2.0), 1.0, colors.text);
        paint.rect_filled(block(0.55, y + 3.0, 0.13, 2.0), 1.0, colors.link);
    }
    paint.rect_filled(block(0.0, 48.0, 1.0, 11.0), 2.0, colors.panel);
    paint.circle_filled(
        egui::pos2(rect.left() + 8.0, rect.bottom() - 5.5),
        3.2,
        colors.accent,
    );
    paint.rect_filled(block(0.23, 53.0, 0.68, 2.0), 1.0, colors.rail);
    paint.rect_filled(block(0.23, 53.0, 0.29, 2.0), 1.0, colors.accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_tints_accents_and_ignores_black_borders() {
        let mut pixels = egui::ColorImage::filled([8, 8], Color32::BLACK);
        assert_eq!(artwork_palette(&pixels), Palette::RUMBY);
        pixels.pixels[4..26].fill(rgb(0x2060ff));
        let p = artwork_palette(&pixels);
        assert!(p.accent.b() > p.accent.r());
        assert!(contrast(p.on_accent, p.accent) >= 4.5);
    }

    #[test]
    fn qt_preferences_supply_the_active_palette_by_brightness() {
        let mut system = SystemPalettes::default();
        let fallback = system.dark;
        system.apply_qt_preferences(&[
            "[Colors:View]\nBackgroundNormal=250, 248, 246\nForegroundNormal=5,6,7",
            "[Colors:View]\nBackgroundNormal=240,240,240\nForegroundLink=34,64,128\n\
             [Colors:Window]\nBackgroundNormal=244,245,246\n\
             [Colors:Selection]\nBackgroundNormal=57,115,189",
        ]);
        let active = Theme::SystemLight.palette(&system);
        assert_eq!(active.background, rgb(0xfaf8f6));
        assert_eq!(active.panel, rgb(0xf4f5f6));
        assert_eq!(active.text, rgb(0x050607));
        assert_eq!(active.link, rgb(0x224080));
        assert_eq!(active.accent, rgb(0x3973bd));
        assert_eq!(Theme::SystemDark.palette(&system), fallback);

        system.apply_qt_preferences(&[
            "[Colors:Window]\nBackgroundNormal=21,27,33\n[Colors:View]\nBackgroundNormal=11,13,14",
        ]);
        assert_eq!(Theme::SystemDark.palette(&system).panel, rgb(0x151b21));
        assert_eq!(Theme::SystemLight.palette(&system), active);
    }

    #[test]
    fn preset_text_roles_have_readable_contrast() {
        let system = SystemPalettes::default();
        for theme in Theme::ALL {
            let original = theme.palette(&system);
            for colors in [original, original.dark_variant()] {
                for (text, background) in [
                    (colors.text, colors.background),
                    (colors.text, colors.control),
                    (colors.text, colors.selection),
                    (colors.on_accent, colors.accent),
                    (colors.muted, colors.panel),
                    (colors.link, colors.selection),
                    (colors.highlight, colors.selection),
                ] {
                    assert!(contrast(text, background) >= 4.5, "{}", theme.label());
                }
            }
        }
    }

    #[test]
    fn gallery_cards_select_a_palette_with_uniform_logical_text() {
        let ctx = Context::default();
        let system = SystemPalettes::default();
        apply(&ctx, Palette::RUMBY);
        let input = |events| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(580.0, 420.0),
            )),
            events,
            ..Default::default()
        };
        let mut chosen = None;
        let initial = ctx.run_ui(input(vec![]), |ui| {
            chosen = gallery(ui, Theme::Rumby, &system);
        });
        assert!(chosen.is_none());
        let caption = |label| {
            initial
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text),
                    _ => None,
                })
                .unwrap()
        };
        for theme in Theme::ALL {
            let text = caption(theme.label());
            assert!(text.pos.y + text.galley.size().y <= 420.0);
            for section in &text.galley.job.sections {
                assert_eq!(section.format.font_id.size, 14.0);
            }
        }
        let caption = caption(Theme::SolarizedLight.label());
        let target = caption.pos + egui::vec2(caption.galley.size().x / 2.0, -20.0);
        let pointer = |pressed| egui::Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(target), pointer(true)],
            vec![pointer(false)],
        ] {
            let _ = ctx.run_ui(input(events), |ui| {
                chosen = gallery(ui, Theme::Rumby, &system);
            });
        }
        let colors = chosen.unwrap().palette(&system);
        assert_eq!(chosen, Some(Theme::SolarizedLight));
        apply(&ctx, colors);
        let _ = ctx.run_ui(input(vec![]), |ui| {
            assert_eq!(palette(ui), colors);
            assert!(!ui.visuals().dark_mode);
            assert_eq!(ui.visuals().panel_fill, colors.background);
            assert!(
                ui.style()
                    .text_styles
                    .values()
                    .all(|font| font.size == 14.0)
            );
        });
    }
}
