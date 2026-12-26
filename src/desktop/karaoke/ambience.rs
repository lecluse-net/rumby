use super::super::{
    random_index,
    view::{accent, settings_card, settings_layout},
};
use super::{Lights, Quality};
use crate::desktop::i18n::{msg, tr};
use eframe::egui::{self, Color32, Ui};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};

macro_rules! themes {
    ($($id:ident, $name:literal, $left:literal, $right:literal $(, $file:literal)?;)+) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
        pub enum Theme { $($id),+ }

        impl Theme {
            pub const ALL: &[Self] = &[$(Self::$id),+];
            pub fn label(self) -> &'static str { match self { $(Self::$id => tr($name)),+ } }
            pub fn colors(self) -> [Color32;2] {
                let rgb: [u32;2] = match self { $(Self::$id => [$left,$right]),+ };
                rgb.map(|c|Color32::from_rgb((c>>16) as u8,(c>>8) as u8,c as u8))
            }
            pub fn image(self, uhd:bool) -> Option<&'static [u8]> {
                match self {
                    $($(Self::$id => Some(if uhd {
                        include_bytes!(concat!("../../../assets/ambiances/", $file, "-4k.jpg"))
                    } else {
                        include_bytes!(concat!("../../../assets/ambiances/", $file, ".jpg"))
                    }),)?)+
                    _=>None,
                }
            }
        }
    };
}

themes! {
    Classical, "Classique", 0x7bbaff, 0xffc566, "cathedral";
    Rock, "Rock", 0xff8738, 0x43cfff, "rock";
    Metal, "Métal", 0xff371b, 0xffc27a, "metal";
    Pop, "Pop", 0xff69b1, 0x83eaff;
    Disco, "Disco", 0xff3fbd, 0x49effc;
    Electro, "Électro / EDM", 0x0aeaff, 0x9940ff;
    Techno, "Techno", 0xfd4137, 0xe7f5ff;
    Synthwave, "Synthwave", 0xff3baf, 0x46c6ff;
    Jazz, "Jazz", 0xffba57, 0xcf6140, "jazz";
    Blues, "Blues", 0x46a6ff, 0xff9f37, "blues";
    Soul, "Soul / R&B", 0xffc972, 0xc063ff, "soul";
    Rap, "Rap / Hip-hop", 0x8877ff, 0xff4076, "rap";
    Reggae, "Reggae", 0x59e593, 0xffb335, "reggae";
    Latin, "Latino", 0xff6549, 0xffc945, "latin";
    Country, "Country", 0xff8840, 0xffdc83, "country";
    Folk, "Folk / Acoustique", 0x7bdcb1, 0xffbc58, "folk";
    Chanson, "Chanson française", 0xffbc69, 0xe64460, "chanson";
    Cinema, "Musique de film", 0x7ec5ff, 0xffc37b, "cinema";
    Ambient, "Ambient / Chill", 0x50e4cf, 0xa2a0ff;
    World, "Musiques du monde", 0xf6ad47, 0x1fd1ce, "world";
    Darkwave, "Gothique / Darkwave", 0xaf72ff, 0x7796ff, "darkwave";
    Funk, "Funk", 0xff9040, 0x9dfa47;
}

fn normalize(input: &str) -> String {
    input
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'ç' => 'c',
            'ñ' => 'n',
            'ï' | 'î' | 'í' | 'ì' => 'i',
            'ö' | 'ô' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

// The same lookup handles "post-rock", "post rock" and "postrock".
const GENRES: &str = include_str!("../../../assets/ambiances/genres.txt");
const ARTISTS: &str = include_str!("../../../assets/ambiances/artists.txt");
static INDEX: LazyLock<HashMap<String, Theme>> = LazyLock::new(|| index(GENRES));
static ARTIST_INDEX: LazyLock<HashMap<String, Theme>> = LazyLock::new(|| index(ARTISTS));

fn index(catalog: &str) -> HashMap<String, Theme> {
    let mut index = HashMap::new();
    for row in catalog.lines() {
        let (id, names) = row.split_once(':').unwrap();
        let theme = Theme::ALL
            .iter()
            .copied()
            .find(|t| format!("{t:?}") == id)
            .unwrap();
        for name in names.split('|') {
            let key = normalize(name).replace(' ', "");
            assert!(
                !key.is_empty() && index.insert(key, theme).is_none(),
                "empty or duplicate keyword: {name}"
            );
        }
    }
    index
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Match {
    pub main: Option<Theme>,
    pub accent: Option<Theme>,
}

pub fn classify(genre: &str) -> Match {
    use Theme::*;
    let mut scores = [0u16; Theme::ALL.len()];
    for tag in genre.split(['/', ';', ',', '|']) {
        let normalized = normalize(tag);
        let words: Vec<_> = normalized.split_whitespace().collect();
        // Preserve the family of compound names missing from the catalogue.
        for word in &words {
            let family = if word.ends_with("metal") || word.ends_with("metalcore") {
                Metal
            } else if word.ends_with("rock") || word.ends_with("punk") {
                Rock
            } else if word.ends_with("jazz") {
                Jazz
            } else if word.ends_with("folk") {
                Folk
            } else if word.ends_with("techno") {
                Techno
            } else {
                continue;
            };
            let score = &mut scores[family as usize];
            *score = (*score).max(5);
        }
        // Prefer a complete compound genre, retain subgenres as lighting accents.
        for start in 0..words.len() {
            let mut phrase = String::new();
            for (i, word) in words[start..].iter().take(6).enumerate() {
                phrase.push_str(word);
                let Some(&theme) = INDEX.get(&phrase) else {
                    continue;
                };
                let exact = start == 0 && i + 1 == words.len();
                let priority = match theme {
                    Metal => 6,
                    Rock => 5,
                    Pop => 0,
                    _ => 2,
                };
                let score = 10 + priority + 8 * i as u16 + if exact { 64 } else { 0 };
                let value = &mut scores[theme as usize];
                *value = (*value).max(score);
            }
        }
    }
    let mut ranked = Theme::ALL
        .iter()
        .copied()
        .filter(|t| scores[*t as usize] > 0)
        .collect::<Vec<_>>();
    ranked.sort_by_key(|t| std::cmp::Reverse(scores[*t as usize]));
    Match {
        main: ranked.first().copied(),
        accent: ranked.get(1).copied(),
    }
}

// A full credit wins over splitting collaborators (AC/DC, Earth, Wind & Fire).
// Never match a short artist name inside an unrelated name.
fn detect<'a>(genre: &'a str, artist: &'a str) -> (Match, &'a str) {
    let by_genre = classify(genre);
    if by_genre.main.is_some() || artist.trim().is_empty() {
        return (by_genre, genre);
    }
    let lookup = |name: &str| ARTIST_INDEX.get(&normalize(name).replace(' ', "")).copied();
    let main = lookup(artist).or_else(|| {
        let lower = artist.to_lowercase();
        let first = lower.split([',', ';', '|']).next()?;
        let end = [
            " feat.",
            " feat ",
            " ft.",
            " ft ",
            " featuring ",
            " & ",
            " x ",
        ]
        .iter()
        .filter_map(|separator| first.find(separator))
        .min()
        .unwrap_or(first.len());
        lookup(&first[..end])
    });
    if main.is_some() {
        (Match { main, accent: None }, artist)
    } else {
        (by_genre, genre)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Auto,
    Random,
    Procedural,
    Fixed(Theme),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub quality: Quality,
    pub intensity: u8,
    pub bass: u8,
    pub gentle: bool,
    pub detached: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            quality: Quality::Auto,
            intensity: 100,
            bass: 100,
            gentle: false,
            detached: false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Selection {
    genre: String,
    artist: String,
    detected: Match,
    random: Option<(u64, Theme)>,
}
impl Selection {
    pub fn select(&mut self, genre: &str, artist: &str, version: u64, mode: Mode) -> Match {
        if genre != self.genre || artist != self.artist {
            genre.clone_into(&mut self.genre);
            artist.clone_into(&mut self.artist);
            self.detected = detect(genre, artist).0;
        }
        let main = match mode {
            Mode::Auto | Mode::Procedural => return self.detected,
            Mode::Fixed(theme) => theme,
            Mode::Random => {
                if self.random.is_none_or(|(v, _)| v != version) {
                    self.random = Some((version, Theme::ALL[random_index(Theme::ALL.len())]));
                }
                self.random.unwrap().1
            }
        };
        Match {
            main: Some(main),
            accent: None,
        }
    }
}

impl Settings {
    pub fn lights(self, mut lights: Lights) -> Lights {
        lights.pulse = (lights.pulse * self.bass.min(200) as f32 / 100.).min(1.);
        lights.bass = lights
            .bass
            .map(|v| (v * self.bass.min(200) as f32 / 100.).min(1.));
        if self.gentle {
            lights.pulse *= 0.25;
            lights.sparkle *= 0.35;
            lights.drive *= 0.55;
        }
        lights
    }

    pub fn panel(&mut self, ui: &mut Ui, genre: &str, artist: &str) {
        settings_layout(ui, |ui| {
            ui.checkbox(
                &mut self.detached,
                tr("Ouvrir le karaoké dans une fenêtre séparée"),
            );
            ui.add_space(10.);
            settings_card(ui, tr("Ambiance du karaoké"), |ui| {
                self.theme_controls(ui, genre, artist)
            });
            ui.add_space(10.);
            settings_card(ui, tr("Effets visuels"), |ui| self.effect_controls(ui));
            ui.add_space(10.);
            settings_card(ui, tr("Aperçu"), |ui| {
                ui.vertical_centered(|ui| preview(ui, *self, genre, artist));
            });
        });
    }

    fn theme_controls(&mut self, ui: &mut Ui, genre: &str, artist: &str) {
        let (detected, label) = detect(genre, artist);
        let last_fixed = ui.id().with("last-fixed-ambience");
        let fixed = match self.mode {
            Mode::Fixed(theme) => theme,
            _ => ui
                .data(|d| d.get_temp::<Theme>(last_fixed))
                .or(detected.main)
                .unwrap_or(Theme::Rock),
        };
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Auto, tr("Selon le genre")),
                (Mode::Random, tr("Aléatoire par morceau")),
                (Mode::Procedural, tr("Sans image de fond")),
                (Mode::Fixed(fixed), tr("Ambiance fixe")),
            ] {
                ui.radio_value(&mut self.mode, mode, label);
            }
        });
        ui.separator();
        ui.weak(tr("Choisir un thème active le mode fixe."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
            ui.spacing_mut().button_padding.x = 11.;
            for &theme in Theme::ALL {
                let mode = Mode::Fixed(theme);
                let button = if self.mode == mode {
                    accent(ui, format!("✔  {}", theme.label())).selected(true)
                } else {
                    egui::Button::new(theme.label())
                };
                if ui.add(button.min_size(egui::vec2(0., 28.))).clicked() {
                    self.mode = mode;
                }
            }
        });
        if let Mode::Fixed(theme) = self.mode {
            ui.data_mut(|d| d.insert_temp(last_fixed, theme));
        }
        let choice = match self.mode {
            Mode::Fixed(theme) => msg!("Ambiance fixe · {}", [], theme.label()),
            Mode::Random => tr("Aléatoire · Une ambiance par morceau").to_owned(),
            Mode::Auto | Mode::Procedural => {
                let mode = if self.mode == Mode::Auto {
                    tr("Selon le genre")
                } else {
                    tr("Sans image de fond")
                };
                let theme = detected.main.map_or(tr("Selon le rythme"), Theme::label);
                if label.is_empty() {
                    format!("{mode} · {theme}")
                } else {
                    format!("{mode} · {label} → {theme}")
                }
            }
        };
        ui.strong(choice);
    }

    fn effect_controls(&mut self, ui: &mut Ui) {
        ui.spacing_mut().slider_width = (ui.available_width() * 0.4).clamp(110., 300.);
        ui.add(
            egui::Slider::new(&mut self.intensity, 0..=100)
                .suffix(" %")
                .text(tr("Intensité des effets")),
        );
        ui.add(
            egui::Slider::new(&mut self.bass, 0..=200)
                .suffix(" %")
                .text(tr("Réactivité aux basses")),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Qualité des animations"));
            for (quality, label) in [
                (Quality::Auto, tr("Automatique")),
                (Quality::High, tr("Élevée")),
                (Quality::Balanced, tr("Équilibrée")),
                (Quality::Economy, tr("Économique")),
            ] {
                ui.radio_value(&mut self.quality, quality, label);
            }
        });
        ui.checkbox(&mut self.gentle, tr("Réduire les effets rapides"));
        if ui.button(tr("Rétablir les réglages par défaut")).clicked() {
            *self = Default::default();
        }
    }
}

fn preview(ui: &mut Ui, settings: Settings, genre: &str, artist: &str) {
    use super::{
        MusicTags, Stage,
        visuals::{Style, paint_stage},
    };
    let width = ui.available_width().min(900.);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, width * 9. / 16.), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let id = ui.id().with("ambience-preview");
    let (mut selection, mut stage) = ui
        .ctx()
        .data(|d| d.get_temp::<(Selection, Stage)>(id))
        .unwrap_or_default();
    let choice = selection.select(genre, artist, 0, settings.mode);
    let time = ui.input(|i| i.time);
    stage.lights = settings.lights(Lights {
        drive: 0.6,
        bpm: 116.,
        kick_bpm: None,
        pulse: (-6. * (time as f32 * 116. / 60.).fract()).exp(),
        sparkle: 0.4,
        bass: [0., 2.2].map(|p| 0.48 + 0.38 * (time as f32 * 2.4 + p).sin()),
        treble: [1., 3.].map(|p| 0.45 + 0.35 * (time as f32 * 3.1 + p).sin()),
    });
    stage.instrumental = 1.;
    stage.levels = [0.78; 2];
    let tags = MusicTags {
        genre: genre.to_owned(),
        ..Default::default()
    };
    let style = Style::selected(&tags, None, stage.lights, choice, settings);
    stage.show.style = style;
    stage.show.advance(0, time, stage.levels, stage.lights);
    ui.painter()
        .rect_filled(rect, 0., Color32::from_rgb(10, 10, 19));
    paint_stage(ui, rect, super::super::appearance::Palette::RUMBY, stage);
    ui.ctx().data_mut(|d| d.insert_temp(id, (selection, stage)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(40));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_catalog_entry_resolves_to_its_declared_theme() {
        for (catalog, expected) in [(GENRES, 2877), (ARTISTS, 1222)] {
            let mut count = 0;
            for row in catalog.lines() {
                let (id, names) = row.split_once(':').unwrap();
                for name in names.split('|') {
                    let matched = if catalog == GENRES {
                        classify(name)
                    } else {
                        detect("", name).0
                    };
                    assert_eq!(format!("{:?}", matched.main.unwrap()), id, "{name}");
                    count += 1;
                }
            }
            assert_eq!(count, expected);
        }
    }

    #[test]
    fn artist_is_a_fallback_and_changes_invalidate_the_selection() {
        use Theme::*;
        let mut s = Selection::default();
        for (genre, artist, expected) in [
            ("", "RAMMSTEIN", Some(Metal)),
            ("", "Hans Zimmer", Some(Cinema)),
            ("unknown", "Édith Piaf", Some(Chanson)),
            ("", "AC/DC", Some(Rock)),
            ("", "Earth, Wind & Fire", Some(Funk)),
            ("", "Daft Punk feat. Pharrell Williams", Some(Electro)),
            ("", "Queen Tribute Band", None),
            ("Soundtrack", "Metallica", Some(Cinema)),
            ("Makina", "Hans Zimmer", Some(Techno)),
            ("", "", None),
        ] {
            assert_eq!(s.select(genre, artist, 1, Mode::Auto).main, expected);
        }
        assert_eq!(detect("Other", "Rammstein").1, "Rammstein");
        assert_eq!(s.select("", "Queen", 1, Mode::Fixed(Jazz)).main, Some(Jazz));
    }

    #[test]
    fn genres_and_compounds() {
        use Theme::*;
        assert!(INDEX.len() >= 500);
        for &t in Theme::ALL {
            assert!(INDEX.values().any(|&v| v == t));
        }
        for (genre, theme) in [
            ("R&B", Soul),
            ("Hip-Hop", Rap),
            ("Chanson FRANÇAISE", Chanson),
            ("Electro Swing", Electro),
            ("Melodic Scandinavian Viking Folk Metal", Metal),
            ("Pop/Rock", Rock),
            ("Variétés françaises", Chanson),
            ("Metal symphonique", Metal),
            ("Lo-fi hip hop", Ambient),
            ("postrock", Rock),
            ("新しい音楽 / jazz fusion", Jazz),
        ] {
            assert_eq!(classify(genre).main, Some(theme), "{genre}");
        }
        assert_eq!(classify("symphonic metal").accent, Some(Classical));
        assert_eq!(classify("folk metal").accent, Some(Folk));
        assert_eq!(classify("unknown"), Match::default());
    }
    #[test]
    fn settings_round_trip_and_default_for_older_profiles() {
        let restored: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(restored, Settings::default());
        let custom = Settings {
            mode: Mode::Fixed(Theme::Folk),
            gentle: true,
            detached: true,
            bass: 180,
            quality: Quality::Economy,
            intensity: 72,
        };
        let saved = serde_json::to_string(&custom).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), custom);
    }

    #[test]
    fn mode_and_fixed_choice_stay_visible_after_clicks() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        let frame = |settings: &mut Settings, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(520., 760.),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| settings.panel(ui, "pop", ""))
                .shapes
                .into_iter()
                .filter_map(|s| {
                    let egui::Shape::Text(t) = s.shape else {
                        return None;
                    };
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                })
                .collect::<HashMap<_, _>>()
        };
        let mut labels = frame(&mut settings, vec![]);
        for (button, mode, summary) in [
            ("Disco", Mode::Fixed(Theme::Disco), "Ambiance fixe · Disco"),
            (
                "Aléatoire par morceau",
                Mode::Random,
                "Aléatoire · Une ambiance par morceau",
            ),
            (
                "Sans image de fond",
                Mode::Procedural,
                "Sans image de fond · pop → Pop",
            ),
            ("Selon le genre", Mode::Auto, "Selon le genre · pop → Pop"),
            (
                "Ambiance fixe",
                Mode::Fixed(Theme::Disco),
                "Ambiance fixe · Disco",
            ),
        ] {
            let pos = labels[button];
            for pressed in [true, false] {
                frame(
                    &mut settings,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            labels = frame(&mut settings, vec![]);
            assert_eq!(settings.mode, mode);
            assert!(labels.contains_key(summary));
            assert_eq!(
                labels.contains_key("✔  Disco"),
                matches!(mode, Mode::Fixed(_))
            );
        }
    }

    #[test]
    fn settings_show_a_live_preview() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(710., 1400.),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            let width = ui.available_width();
            settings.panel(ui, "synthwave", "");
            assert!(ui.min_rect().width() <= width + 1.);
        });
        let headings: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                matches!(
                    t.galley.text(),
                    "Ambiance du karaoké" | "Effets visuels" | "Aperçu"
                )
                .then_some(t.pos)
            })
            .collect();
        assert_eq!(headings.len(), 3);
        assert!(
            headings
                .windows(2)
                .all(|pair| pair[0].x == pair[1].x && pair[0].y < pair[1].y)
        );
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Mesh(mesh) if mesh.is_valid() && mesh.vertices.len()>200)));
    }

    #[test]
    fn mode_and_tags_can_change_during_playback() {
        let mut s = Selection::default();
        let r = s.select("rock", "", 1, Mode::Random);
        assert_eq!(s.select("jazz", "", 1, Mode::Random), r);
        assert_eq!(s.select("jazz", "", 1, Mode::Auto).main, Some(Theme::Jazz));
        assert_eq!(
            s.select("jazz", "", 1, Mode::Fixed(Theme::Folk)).main,
            Some(Theme::Folk)
        );
        assert_eq!(
            s.select("techno", "", 1, Mode::Procedural).main,
            Some(Theme::Techno)
        );
    }
}
