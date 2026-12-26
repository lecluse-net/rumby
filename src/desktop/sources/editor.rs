use super::super::{
    appearance::palette,
    view::{accent, direct_edit, surface},
};
use super::*;
use crate::desktop::i18n::{msg, tr};
use eframe::egui::{self, Button, Panel, RichText, ScrollArea, TextEdit, Ui};
use std::time::Duration;

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Selection {
    #[default]
    Empty,
    Config(usize),
}

#[derive(Default)]
pub(super) struct Editor {
    selected: Selection,
    refresh: bool,
    picker: Option<std::thread::JoinHandle<std::result::Result<Option<String>, String>>>,
    error: Option<String>,
}

#[cfg(target_os = "macos")]
fn choose_directory() -> std::result::Result<Option<String>, String> {
    crate::desktop::dialogs::choose_directory()
        .map(|path| path.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn choose_directory() -> std::result::Result<Option<String>, String> {
    #[cfg(unix)]
    let output = crate::platform::command("kdialog")
        .args(["--getexistingdirectory", ""])
        .env_remove("EMBY_TOKEN")
        .output();
    #[cfg(windows)]
    let output = crate::platform::command("powershell.exe")
        .args([
            "-NoProfile",
            "-STA",
            "-Command",
            r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
        Add-Type -AssemblyName System.Windows.Forms
        $picker=New-Object System.Windows.Forms.FolderBrowserDialog
        if ($picker.ShowDialog() -eq 'OK') { [Console]::Write($picker.SelectedPath) }"#,
        ])
        .env_remove("EMBY_TOKEN")
        .output();
    let output = output.map_err(|e| msg!("Sélection du dossier impossible · {e}", [e]))?;
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(tr("Sélection du dossier impossible.").into());
    }
    let path = String::from_utf8(output.stdout).map_err(|_| tr("Le chemin doit être en UTF-8."))?;
    let path = path.trim_end_matches(['\n', '\r']);
    Ok((!path.is_empty()).then(|| path.to_owned()))
}

impl Sources {
    pub(in crate::desktop) fn begin_edit(&mut self) {
        self.draft = self.configs.clone();
        let selection = if self.draft.is_empty() {
            Selection::Empty
        } else {
            Selection::Config(0)
        };
        self.editor = Editor {
            selected: selection,
            ..Default::default()
        };
    }

    fn editor_list(&mut self, ui: &mut Ui, busy: bool) {
        compact_spacing(ui);
        ui.label(RichText::new(tr("Sources")).size(19.).strong());
        ui.menu_button(tr("+ Ajouter une source"), |ui| {
            for kind in [
                Kind::Folder,
                Kind::Jellyfin,
                Kind::Emby,
                Kind::Plex,
                Kind::OpenSubsonic,
            ] {
                if ui.button(kind.label()).clicked() {
                    let mut name = kind.label().to_owned();
                    let mut i = 2;
                    while self.draft.iter().any(|c| c.name == name) {
                        name = format!("{} {i}", kind.label());
                        i += 1;
                    }
                    self.editor.selected = Selection::Config(self.draft.len());
                    self.draft.push(Config {
                        kind,
                        name,
                        ..Default::default()
                    });
                    ui.close();
                }
            }
        });
        if ui
            .add_enabled(
                !busy && self.active_configs().next().is_some() && self.draft == self.configs,
                Button::new(tr("Actualiser les catalogues")),
            )
            .clicked()
        {
            self.editor.refresh = true;
        }
        ui.separator();
        ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .id_salt("source-list")
            .show(ui, |ui| {
                let mut select = |ui: &mut Ui, selection: Selection, name: &str, subtitle: &str| {
                    let selected = self.editor.selected == selection;
                    let label = format!("{name}\n{subtitle}");
                    if ui
                        .add_sized(
                            [ui.available_width(), 40.],
                            Button::new(label)
                                .selected(selected)
                                .frame(selected)
                                .truncate(),
                        )
                        .clicked()
                    {
                        self.editor.selected = selection;
                        self.editor.error = None;
                    }
                };
                for (i, c) in self.draft.iter().enumerate() {
                    let status = match self.collections.get(&c.key()) {
                        _ if !c.enabled => tr("Désactivée").into(),
                        Some(col) if col.loading => tr("En cours…").into(),
                        Some(col) if col.error.is_some() => tr("À vérifier").into(),
                        Some(col) => msg!("{} titres", [], col.rows.len()),
                        None => tr("À enregistrer").into(),
                    };
                    select(
                        ui,
                        Selection::Config(i),
                        &c.name,
                        &format!("{} · {status}", c.kind.label()),
                    );
                }
            });
    }
}

fn compact_spacing(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = egui::vec2(8., 4.);
    ui.spacing_mut().interact_size.y = 24.;
    ui.spacing_mut().button_padding = egui::vec2(9., 4.);
}

fn source_card(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    let colors = palette(ui);
    surface(colors.panel, 10)
        .corner_radius(12)
        .stroke(egui::Stroke::new(1_f32, colors.border))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(17.).strong());
            content(ui);
        });
}

fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str, secret: bool) -> bool {
    ui.horizontal(|ui| {
        let label_width = (ui.available_width() * 0.39).min(275.);
        ui.allocate_ui(egui::vec2(label_width, 0.), |ui| {
            ui.add(egui::Label::new(title).wrap());
        });
        direct_edit(
            ui,
            TextEdit::singleline(value).hint_text(hint).password(secret),
            ui.available_width(),
        )
        .changed()
    })
    .inner
}

fn properties(ui: &mut Ui, c: &mut Config, editor: &mut Editor) {
    ui.checkbox(&mut c.enabled, tr("Source activée"))
        .on_hover_text(tr(
            "Après enregistrement, une source désactivée conserve ses réglages et son index.",
        ));
    if !c.enabled {
        ui.weak(tr("Les morceaux seront masqués et la synchronisation suspendue. Les réglages et le catalogue seront conservés."));
    }
    field(
        ui,
        tr("Nom de la source"),
        &mut c.name,
        tr("Ma musique"),
        false,
    );
    if c.kind == Kind::Folder {
        ui.label(tr("Répertoire de musique"));
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(editor.picker.is_none(), Button::new(tr("Parcourir…")))
                    .clicked()
                {
                    editor.picker = Some(std::thread::spawn(choose_directory));
                }
                direct_edit(
                    ui,
                    TextEdit::singleline(&mut c.address).hint_text(tr("Chemin absolu du dossier")),
                    ui.available_width(),
                );
            });
        });
        if editor.picker.as_ref().is_some_and(|job| job.is_finished()) {
            match editor.picker.take().unwrap().join() {
                Ok(Ok(Some(path))) => {
                    c.address = path;
                    editor.error = None;
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => editor.error = Some(e),
                Err(_) => editor.error = Some(tr("Impossible d’ouvrir le sélecteur.").into()),
            }
        }
        if editor.picker.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        return;
    }
    let hint = match c.kind {
        Kind::Plex => "http://plex.local:32400",
        Kind::OpenSubsonic => "https://music.example.org",
        Kind::Emby => "http://emby.local:8096/emby",
        Kind::Jellyfin => "http://jellyfin.local:8096",
        Kind::Folder => unreachable!(),
    };
    if field(ui, tr("Adresse"), &mut c.address, hint, false) {
        c.token.clear();
    }
    if matches!(c.kind, Kind::Jellyfin | Kind::Emby | Kind::OpenSubsonic) {
        let label = if c.kind == Kind::OpenSubsonic {
            tr("Utilisateur (laisser vide avec une clé API)")
        } else if c.kind == Kind::Emby {
            tr("Nom ou identifiant du compte (facultatif)")
        } else {
            tr("Identifiant utilisateur (facultatif)")
        };
        field(ui, label, &mut c.user, "", false);
    }
    let label = match c.kind {
        Kind::Plex => tr("Jeton X-Plex-Token"),
        Kind::OpenSubsonic if !c.user.is_empty() => tr("Mot de passe"),
        _ => tr("Clé API ou jeton"),
    };
    field(ui, label, &mut c.token, "", true);
    if c.address.starts_with("http://") {
        ui.colored_label(
            palette(ui).warning,
            tr("En HTTP, les identifiants circulent en clair. Préférez HTTPS."),
        );
    }
}

fn folder_panel(
    ui: &mut Ui,
    collection: Option<&Collection>,
    changed: bool,
    automation: &mut local::Automation,
) -> Option<local::Mode> {
    let mut action = None;
    let busy = collection.is_some_and(|c| c.loading);

    source_card(ui, tr("Après chaque scan"), |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(&mut automation.filenames, tr("Compléter hors ligne"));
            ui.checkbox(&mut automation.metadata, tr("Tags et pochettes en ligne"));
            ui.checkbox(
                &mut automation.lyrics,
                tr("Rechercher les paroles manquantes"),
            );
        });
    });

    source_card(ui, tr("Indexation locale"), |ui| {
        ui.label(tr(
            "Inclut les sous-dossiers, les tags et les pochettes locales.",
        ));
        if let Some(c) = collection {
            let covers = c.rows.iter().filter(|r| r.art.is_some()).count();
            ui.label(msg!(
                "{} titres   ·   {covers} avec pochette",
                [covers],
                c.rows.len()
            ));
            if let Some(job) = &c.job {
                let p = job.progress.lock().unwrap().clone();
                if busy {
                    ui.ctx().request_repaint_after(Duration::from_millis(150));
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("{} · {} / {}", p.stage, p.done, p.total));
                    });
                    if p.total > 0 {
                        ui.add(
                            egui::ProgressBar::new(p.done as f32 / p.total as f32)
                                .show_percentage(),
                        );
                    }
                    ui.add(egui::Label::new(p.detail).truncate());
                    if ui.button(tr("Annuler l’opération")).clicked() {
                        job.stop();
                    }
                } else if !p.stage.is_empty() && c.error.is_none() {
                    for warning in &p.warnings {
                        ui.colored_label(palette(ui).warning, warning);
                    }
                    if let Some((tags, lyrics)) = p.missing {
                        ui.label(msg!("Titre, artiste ou album manquant · {}", [], tags));
                        ui.label(msg!("Sans paroles · {}", [], lyrics));
                    }
                    ui.weak(msg!(
                        "{} · {} mises à jour · {} erreurs",
                        [],
                        p.stage,
                        p.changed,
                        p.errors
                    ));
                }
            }
        }
        if !busy {
            let label = if changed {
                tr("Enregistrer les sources et scanner")
            } else {
                tr("Scanner le dossier")
            };
            if ui.add(accent(ui, label)).clicked() {
                action = Some(local::Mode::Scan);
            }
        }
    });

    let enabled = !busy && collection.is_some_and(|c| !c.rows.is_empty());
    source_card(ui, tr("Noms de fichiers"), |ui| {
        ui.label(tr("Si le titre manque, utiliser le format « Artiste - Titre » sans modifier les fichiers."));
        if ui
            .add_enabled(enabled, Button::new(tr("Compléter hors ligne")))
            .clicked()
        {
            action = Some(local::Mode::Filenames);
        }
    });
    source_card(ui, tr("Recherche en ligne"), |ui| {
        ui.label(tr("MusicBrainz reçoit les titres, artistes et albums. Cover Art Archive fournit les pochettes. Les fichiers restent intacts."));
        field(
            ui,
            tr("Contact pour MusicBrainz et LRCLIB"),
            &mut automation.contact,
            tr("E-mail ou URL du projet"),
            false,
        );

        if ui
            .add_enabled(enabled, Button::new(tr("Compléter les données manquantes")))
            .clicked()
        {
            action = Some(local::Mode::Online(automation.contact.trim().to_owned()));
        }
        ui.label(tr("LRCLIB reçoit le titre, l’artiste, l’album et la durée des morceaux sans paroles. Le contact est envoyé au service choisi."));
        if ui
            .add_enabled(
                enabled,
                Button::new(tr("Rechercher les paroles manquantes")),
            )
            .clicked()
        {
            action = Some(local::Mode::Lyrics(automation.contact.trim().to_owned()));
        }
    });
    action
}

impl Desktop {
    pub(in crate::desktop) fn source_editor(&mut self, ui: &mut Ui) {
        let colors = palette(ui);
        let ctx = ui.ctx().clone();
        Panel::left("settings-sources")
            .default_size(245.)
            .size_range(190.0..=340.)
            .resizable(true)
            .frame(surface(colors.panel, 10))
            .show_inside(ui, |ui| {
                ui.add_enabled_ui(self.sources.editor.picker.is_none(), |ui| {
                    let busy = self.sync_busy();
                    self.sources.editor_list(ui, busy)
                });
            });
        if std::mem::take(&mut self.sources.editor.refresh) {
            self.refresh_sources(&ctx);
        }
        let selected = self.sources.editor.selected;
        egui::CentralPanel::default()
            .frame(surface(colors.background, 10))
            .show_inside(ui, |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .id_salt(("source-form", selected))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        compact_spacing(ui);
                        match selected {
                            Selection::Empty => {
                                source_card(ui, tr("Sources musicales"), |ui| {
                                    ui.label(tr(
                                        "Ajoutez une source dans la liste de gauche pour la configurer.",
                                    ));
                                });
                            },
                            Selection::Config(i) => self.edit_config(ui, i, &ctx),
                        }
                    });
            });
    }

    fn edit_config(&mut self, ui: &mut Ui, i: usize, ctx: &Context) {
        let busy = self.sync_busy();
        let s = &mut self.sources;
        let Some(c) = s.draft.get_mut(i) else {
            return;
        };
        source_card(ui, c.kind.label(), |ui| {
            properties(ui, c, &mut s.editor);
            if c.enabled
                && c.kind != Kind::Folder
                && let Some(col) = s.collections.get(&c.key())
            {
                if col.loading {
                    ui.spinner();
                } else {
                    ui.weak(msg!("{} titres", [], col.rows.len()));
                }
            }
        });
        let config = c.clone();
        let key = config.key();
        let collection = s.collections.get(&key).filter(|_| config.enabled);
        let changed = s.draft != s.configs;
        let mut action = None;
        if config.enabled && config.kind == Kind::Folder {
            ui.add_enabled_ui(!busy || collection.is_some_and(|c| c.loading), |ui| {
                action = folder_panel(ui, collection, changed, &mut s.draft[i].automation);
            });
        }
        if let Some(error) = s
            .editor
            .error
            .as_ref()
            .or_else(|| collection.and_then(|c| c.error.as_ref()))
        {
            ui.colored_label(palette(ui).warning, error);
        }
        if let Some(mode) = action {
            let config = s.draft[i].clone();
            if !matches!(mode, local::Mode::Scan) {
                s.editor.error = None;
                self.start_local(config, mode, ctx);
                return;
            }
            let result = (|| -> Result<()> {
                s.validate()?;
                if changed {
                    let mut prefs = Preferences::load()?;
                    prefs.sources = s.draft.clone();
                    prefs.save()?;
                    s.configs = s.draft.clone();
                }
                Ok(())
            })();
            if let Err(e) = result {
                s.editor.error = Some(e.to_string());
                return;
            }
            s.editor.error = None;
            if changed {
                self.refresh_sources(ctx);
            } else {
                self.start_local(config, mode, ctx);
            }
        }

        if config.enabled
            && let Some(server) = config.server()
        {
            source_card(ui, tr("Dossiers à synchroniser"), |ui| {
                if self.emby_account.as_ref() == Some(&server.account_key())
                    && self.server.is_some()
                {
                    self.folder_settings(ui, ctx);
                } else if self.connecting
                    && self.emby_account.as_ref() == Some(&server.account_key())
                {
                    ui.spinner();
                } else if ui
                    .add_enabled(
                        !busy,
                        Button::new(if changed {
                            tr("Enregistrer et choisir les dossiers")
                        } else {
                            tr("Choisir les dossiers")
                        }),
                    )
                    .clicked()
                    && (!changed || self.save_settings(ctx))
                {
                    self.select_library(server, ctx);
                }
            });
        }

        if ui
            .add_enabled(
                self.sources.editor.picker.is_none(),
                Button::new(tr("Retirer cette source")),
            )
            .on_hover_text(tr(
                "Les fichiers ne seront pas supprimés. Validez avec Enregistrer les réglages.",
            ))
            .clicked()
        {
            self.sources.draft.remove(i);
            self.sources.editor.selected = if self.sources.draft.is_empty() {
                Selection::Empty
            } else {
                Selection::Config(i.min(self.sources.draft.len() - 1))
            };
            self.sources.editor.error = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_cards_fit_beside_the_widest_sidebar() {
        let ctx = Context::default();
        for kind in [
            Kind::Folder,
            Kind::Emby,
            Kind::Plex,
            Kind::OpenSubsonic,
            Kind::Jellyfin,
        ] {
            let mut config = Config {
                kind,
                name: kind.label().into(),
                ..Default::default()
            };
            // 760 px settings window, 340 px sidebar, panel margins and scrollbar.
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(370., 1200.),
                )),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                let width = ui.available_width();
                compact_spacing(ui);
                source_card(ui, kind.label(), |ui| {
                    properties(ui, &mut config, &mut Editor::default());
                    ui.weak("100 titres");
                });
                if kind == Kind::Folder {
                    folder_panel(ui, None, true, &mut config.automation);
                } else {
                    if kind == Kind::Emby {
                        source_card(ui, tr("Dossiers à synchroniser"), |ui| {
                            let _ = ui
                                .checkbox(&mut true, tr("Synchroniser toute la bibliothèque Emby"));
                        });
                    }
                    let _ = ui.button(tr("Retirer cette source"));
                    assert!(
                        ui.min_rect().height() <= 340.,
                        "{kind:?} {:?}",
                        ui.min_rect()
                    );
                }
                assert!(
                    ui.min_rect().width() <= width + 1.,
                    "{kind:?} {:?}",
                    ui.min_rect()
                );
            });
        }
    }

    #[test]
    fn empty_editor_has_no_provider_shortcuts_and_activation_is_editable() {
        let ctx = Context::default();
        let mut sources = Sources::default();
        sources.begin_edit();
        let empty = ctx.run_ui(Default::default(), |ui| sources.editor_list(ui, false));
        for entry in empty.shapes {
            if let egui::Shape::Text(t) = entry.shape {
                assert!(!t.galley.text().contains("Plex"));
                assert!(!t.galley.text().contains("Emby"));
            }
        }
        let mut c = Config {
            kind: Kind::Plex,
            name: "Plex".into(),
            ..Default::default()
        };
        let mut render = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440., 360.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| properties(ui, &mut c, &mut sources.editor),
            )
        };
        let out = render(vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Source activée" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        assert!(pos.x < 440.);
        for pressed in [true, false] {
            render(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(!c.enabled);
    }
}
