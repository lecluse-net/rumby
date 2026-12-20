use super::{
    appearance::palette,
    controls::{Icon, IconButtonStyle, icon_button},
    i18n::tr,
};
use eframe::egui::{self, Align, Context, Layout, RichText, TextureHandle, Ui, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Help,
    About,
}

const SITE: &str = "https://lecluse.net";

/// The toolbar is laid out from the right edge towards Settings.
pub(super) fn buttons(ui: &mut Ui, current: &mut Option<Page>) {
    for (page, icon, label) in [
        (Page::About, Icon::About, tr("À propos").to_owned()),
        (Page::Help, Icon::Help, format!("{} (F1)", tr("Aide"))),
    ] {
        if icon_button(
            ui,
            icon,
            &label,
            true,
            *current == Some(page),
            IconButtonStyle::Plain,
        )
        .clicked()
        {
            *current = Some(page);
        }
    }
}

impl Page {
    /// Returns true on Escape, a click outside the dialog or the close button.
    pub(super) fn show(&mut self, ctx: &Context, icon: &TextureHandle) -> bool {
        let size = ctx.content_rect().size();
        let response = egui::Modal::new(egui::Id::new("rumby-help")).show(ctx, |ui| {
            ui.set_width((size.x - 56.).clamp(280., 574.));
            ui.spacing_mut().item_spacing.y = 7.;
            let close = ui
                .horizontal(|ui| {
                    ui.selectable_value(self, Self::Help, tr("Aide"));
                    ui.selectable_value(self, Self::About, tr("À propos"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        icon_button(
                            ui,
                            Icon::Close,
                            tr("Fermer"),
                            true,
                            false,
                            IconButtonStyle::Plain,
                        )
                        .clicked()
                    })
                    .inner
                })
                .inner;
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(("rumby-info", *self as u8))
                .max_height((size.y - 124.).max(120.))
                .auto_shrink([false, true])
                .show(ui, |ui| match self {
                    Self::Help => guide(ui),
                    Self::About => about(ui, icon),
                });
            close
        });
        response.inner || response.should_close()
    }
}

fn guide(ui: &mut Ui) {
    ui.heading(tr("Raccourcis clavier"));
    let colors = palette(ui);
    egui::Grid::new("rumby-keys")
        .num_columns(2)
        .spacing([20., 5.])
        .show(ui, |ui| {
            for (key, action) in [
                (tr("Espace"), format!("{} / {}", tr("Lire"), tr("Pause"))),
                ("Page ↑", tr("Suivant").into()),
                ("Page ↓", tr("Précédent").into()),
                ("Ctrl + O", tr("Ouvrir des fichiers audio").into()),
                ("K", tr("Karaoké").into()),
                ("F", tr("Plein écran").into()),
                (
                    tr("Suppr"),
                    format!(
                        "{} · {} / {}",
                        tr("Retirer la sélection"),
                        tr("File d’attente"),
                        tr("Playlists")
                    ),
                ),
                ("F1", tr("Aide").into()),
                (tr("Échap"), tr("Fermer").into()),
            ] {
                egui::Frame::new()
                    .fill(colors.control)
                    .corner_radius(4.)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.strong(key);
                    });
                ui.label(action);
                ui.end_row();
            }
        });
    ui.separator();
    ui.heading(tr("Sources musicales"));
    ui.label(
        [
            tr("Réglages"),
            tr("Sources musicales"),
            tr("+ Ajouter une source"),
        ]
        .join("  →  "),
    );
    ui.label(tr(
        "Choisissez une source, renseignez ses paramètres puis enregistrez les réglages.",
    ));
    ui.add_space(4.);
    ui.heading(tr("Bibliothèque"));
    ui.label(tr("Double-cliquez sur un titre pour le lire. Glissez des fichiers audio sur la fenêtre pour les ouvrir."));
    ui.label(tr("Clic droit sur un titre, un album, un artiste ou une playlist pour le mettre en file d’attente."));
    ui.add_space(4.);
    ui.heading(tr("Karaoké"));
    ui.label(tr("Pendant la lecture, appuyez sur K pour afficher les paroles et sur F pour passer en plein écran."));
    ui.label([tr("Réglages"), tr("Karaoké"), tr("Ambiance du karaoké")].join("  →  "));
}

fn about(ui: &mut Ui, icon: &TextureHandle) {
    ui.vertical_centered(|ui| {
        ui.add_space(14.);
        ui.add(egui::Image::new(icon).fit_to_exact_size(Vec2::splat(80.)));
        ui.label(RichText::new("Rumby").size(27.).strong());
        ui.label(format!(
            "v{}  ·  {}  ·  {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        ui.add_space(6.);
        ui.label(tr("Lecteur de musique et karaoké"));
        ui.label(format!(
            "{}  ·  Emby  ·  Jellyfin  ·  Plex  ·  Navidrome",
            tr("Dossier local")
        ));
        ui.add_space(8.);
        ui.label("Rust  ·  egui  ·  FFmpeg");
        ui.add_space(10.);
        ui.hyperlink_to("© 2026 lecluse.net", SITE);
        ui.add_space(12.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, FullOutput, Pos2, Rect, Shape};

    fn text_position(out: &FullOutput, label: &str) -> Pos2 {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {label}"))
    }

    fn click(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn help_and_about_open_from_the_right_in_toolbar_order() {
        let ctx = Context::default();
        let mut current = None;
        let mut draw = |events| {
            let out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        buttons(ui, &mut current);
                        let _ = ui.button(tr("Réglages"));
                    });
                },
            );
            (out, current)
        };
        let (out, _) = draw(vec![]);
        let settings = text_position(&out, tr("Réglages"));
        let help = text_position(&out, "?");
        let about = text_position(&out, "i");
        assert!(settings.x < help.x && help.x < about.x);
        for (pos, page) in [(help, Page::Help), (about, Page::About)] {
            draw(click(pos, true));
            assert_eq!(draw(click(pos, false)).1, Some(page));
        }
    }

    #[test]
    fn guide_switches_to_about_with_a_working_site_link() {
        let ctx = Context::default();
        let icon = ctx.load_texture(
            "test",
            egui::ColorImage::filled([8, 8], egui::Color32::WHITE),
            Default::default(),
        );
        let mut page = Page::Help;
        let mut draw = |events| {
            let mut closed = false;
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 560.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.disable();
                    closed = page.show(&ctx, &icon);
                },
            );
            (out, closed)
        };
        draw(vec![]);
        let (out, _) = draw(vec![]);
        for key in ["Ctrl + O", "Page ↑", "Page ↓", "F", "K", "F1"] {
            text_position(&out, key);
        }
        let about = text_position(&out, tr("À propos"));
        draw(click(about, true));
        draw(click(about, false));
        draw(vec![]);
        let (out, _) = draw(vec![]);
        let link = text_position(&out, "© 2026 lecluse.net");
        draw(click(link, true));
        let (out, _) = draw(click(link, false));
        assert!(out.platform_output.commands.iter().any(
            |c| matches!(c,egui::OutputCommand::OpenUrl(url) if url.url=="https://lecluse.net")
        ));
        let (_, closed) = draw(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(closed);
    }
}
