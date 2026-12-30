mod arena;
mod atmosphere;
mod backdrop;
use super::ambience::{self, Mode, Settings, Theme};
mod cathedral;
mod club;
mod dancers;
mod disco;
mod festival;
mod floor;
mod scenes;
mod sets;
mod sky;
mod skyline;
mod sources;
mod spots;
use spots::Spots;
mod swarm;

use super::super::{appearance::Palette, random_index};
use super::{Lights, MusicTags, Stage};
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Ui, Vec2};

// Extend the time between scene and pattern changes only. Motion, fades
// and choreography keep using the original seconds and musical beats.
const AMBIENCE_HOLD: f32 = 3.0;
const LIGHT_PATTERN_BEATS: f32 = 16.0 * AMBIENCE_HOLD;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Background {
    Tunnel,
    Stars,
    Galaxy,
    Silk,
    Fireworks,
    Lanterns,
    Fireflies,
    Waves,
    Petals,
    Eclipse,
    Constellations,
    Prism,
    Orbits,
    Fountain,
    Peaks,
    Rose,
    Pendulums,
    Warp,
    Lightning,
    Vortex,
    City,
    Kaleidoscope,
    Comets,
    #[default]
    Drones,
}

impl Background {
    const ALL: [Self; 24] = {
        use Background::*;
        [
            Drones,
            Tunnel,
            Stars,
            Galaxy,
            Silk,
            Fireworks,
            Lanterns,
            Fireflies,
            Waves,
            Petals,
            Eclipse,
            Constellations,
            Prism,
            Orbits,
            Fountain,
            Peaks,
            Rose,
            Pendulums,
            Warp,
            Lightning,
            Vortex,
            City,
            Kaleidoscope,
            Comets,
        ]
    };

    fn eligible(self, calm: bool, energetic: bool) -> bool {
        use Background::*;
        match self {
            Fireworks | Warp | Lightning | Vortex | Kaleidoscope | Comets => energetic,
            Lanterns | Fireflies | Petals | Pendulums | Eclipse | Stars => !energetic,
            Fountain | City | Prism => !calm,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Lighting {
    #[default]
    Jets,
    Concert,
    Aurora,
}

#[derive(Clone, Copy, Default)]
struct Cycle<T> {
    current: T,
    previous: T,
    elapsed: f32,
    duration: f32,
}

impl<T: Copy + PartialEq> Cycle<T> {
    fn advance<const N: usize>(&mut self, dt: f32, changed: bool, minimum: f32, choices: [T; N]) {
        self.elapsed += dt;
        if self.duration == 0.0 {
            self.duration = minimum * AMBIENCE_HOLD;
        }
        if changed || self.elapsed >= self.duration {
            // Give the preferred scene twice the weight. With enough choices,
            // skip the previous scene as well to avoid alternating the same pair.
            let mut candidates = choices
                .into_iter()
                .filter(|&scene| scene != self.current && (N <= 3 || scene != self.previous));
            let first = candidates.next().unwrap();
            let roll = random_index(candidates.clone().count() + 2);
            let next = if roll < 2 {
                first
            } else {
                candidates.nth(roll - 2).unwrap()
            };
            self.previous = self.current;
            self.current = next;
            self.duration = (minimum + random_index(13) as f32) * AMBIENCE_HOLD;
            self.elapsed = 0.0;
        }
    }

    fn layers(&self) -> [(T, f32); 2] {
        let t = (self.elapsed / 3.0).min(1.0);
        let mix = if self.current == self.previous {
            1.0
        } else {
            t * t * (3.0 - 2.0 * t)
        };
        [(self.previous, 1.0 - mix), (self.current, mix)]
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Style {
    selection: ambience::Match,
    settings: Settings,
    rock: bool,
    gothic: bool,
    dance: bool,
    festival: bool,
    year: Option<u32>,
    bpm: f32,
}

impl Style {
    #[cfg(test)]
    fn for_track(tags: &MusicTags, player_bpm: Option<f32>, lights: Lights) -> Self {
        Self::selected(
            tags,
            player_bpm,
            lights,
            ambience::classify(&tags.genre),
            Settings::default(),
        )
    }

    pub(super) fn selected(
        tags: &MusicTags,
        player_bpm: Option<f32>,
        lights: Lights,
        selection: ambience::Match,
        settings: Settings,
    ) -> Self {
        use Theme::*;
        let bpm = player_bpm
            .filter(|v| (30.0..=300.0).contains(v))
            .or(tags.bpm)
            .unwrap_or(lights.bpm);
        let rock = matches!(selection.main, Some(Rock | Metal)) || selection.accent == Some(Rock);
        let gothic = selection.main == Some(Classical);
        // Trance shares the electro catalogue. Keep its original palette and
        // scenery, but give it the same stage as techno. Respect manual themes.
        let festival = selection.main == Some(Techno)
            || (matches!(settings.mode, Mode::Auto | Mode::Procedural)
                && matches!(selection.main, Some(Electro | Ambient) | None)
                && (selection.accent == Some(Techno)
                    || tags.genre.split(|c: char| !c.is_alphanumeric()).any(|tag| {
                        let tag = tag.to_ascii_lowercase();
                        tag.ends_with("trance") || tag.starts_with("trance")
                    })));
        let dance = match selection.main {
            Some(Disco | Funk | Electro) => true,
            Some(Pop) => bpm >= 105.,
            None => bpm >= 112. && lights.drive > 0.5,
            _ => false,
        };
        Self {
            selection,
            settings,
            rock,
            gothic,
            dance,
            festival,
            year: tags.year,
            bpm,
        }
    }

    fn image(self) -> Option<Theme> {
        self.selection
            .main
            .filter(|theme| self.settings.mode != Mode::Procedural && theme.image(false).is_some())
    }

    fn scenes(self) -> &'static [Background] {
        use Background::*;
        use Theme::*;
        match self.selection.main {
            Some(Classical | Jazz | Blues | Soul | Chanson) => {
                &[Silk, Fireflies, Stars, Lanterns, Rose]
            }
            Some(Folk | Country | World | Reggae | Latin) => {
                &[Fireflies, Lanterns, Petals, Waves, Stars]
            }
            Some(Ambient | Cinema) => {
                &[Galaxy, Stars, Constellations, Silk, Eclipse, Waves, Orbits]
            }
            Some(Rock) => &[Peaks, Fireworks, Tunnel, Lightning, Prism, Comets],
            Some(Metal) => &[Lightning, Peaks, Vortex, Fireworks, Eclipse, Tunnel],
            Some(Pop) => &[Petals, Fountain, Prism, Fireworks, Rose, Silk],
            Some(Techno) => &[Tunnel, Prism, Warp, Peaks, Pendulums],
            Some(Electro) => &[
                Tunnel,
                Warp,
                Vortex,
                Lightning,
                Prism,
                Kaleidoscope,
                Orbits,
                Waves,
            ],
            Some(Disco) => &[Orbits, Fountain, Prism, Stars, Fireworks],
            Some(Synthwave) => &[City, Eclipse, Peaks, Stars, Comets],
            Some(Funk) => &[Kaleidoscope, Vortex, Orbits, Rose, Waves],
            Some(Darkwave) => &[Eclipse, Lightning, Stars, Constellations, Silk],
            Some(Rap) => &[City, Peaks, Prism, Comets, Tunnel],
            None => &Background::ALL,
        }
    }

    fn gentle(self) -> bool {
        self.settings.gentle
            || !self.festival
                && matches!(
                    self.selection.main,
                    Some(
                        Theme::Folk
                            | Theme::Ambient
                            | Theme::Jazz
                            | Theme::Blues
                            | Theme::Classical
                            | Theme::Chanson
                    )
                )
    }

    fn palette(self) -> [Color32; 4] {
        let rgb = Color32::from_rgb;
        let mut colors = match self.year {
            Some(1..=1979) => [
                rgb(255, 169, 44),
                rgb(245, 74, 45),
                rgb(255, 222, 107),
                rgb(38, 196, 150),
            ],
            Some(1980..=1999) => [
                rgb(252, 71, 172),
                rgb(120, 74, 245),
                rgb(36, 219, 251),
                rgb(255, 176, 60),
            ],
            _ => [
                rgb(64, 210, 232),
                rgb(231, 125, 191),
                rgb(117, 89, 255),
                rgb(46, 234, 167),
            ],
        };
        if let Some(main) = self.selection.main {
            let hues = main.colors();
            for (i, c) in colors.iter_mut().enumerate() {
                *c = c.lerp_to_gamma(hues[i % 2], if i < 2 { 0.83 } else { 0.38 });
            }
            if let Some(accent) = self.selection.accent {
                colors[1] = colors[1].lerp_to_gamma(accent.colors()[0], 0.48);
            }
        }
        colors
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Show {
    pub(super) style: Style,
    program_key: Option<(Option<Theme>, bool)>,
    envelope: Option<f32>,
    seconds: f32,
    jets: atmosphere::Jets,
    daylight: cathedral::Daylight,
    beats: f32,
    groove: dancers::Groove,
    cast: dancers::Cast,
    dance: f32,
    rock: f32,
    gothic: f32,
    background: Cycle<Background>,
    lighting: Cycle<Lighting>,
    club_offset: usize,
    spots: Cycle<Spots>,
    motion: f32,
    flight: f32,
    program: usize,
    seen: u32,
    scenes_before_flight: usize,
    warmth: f32,
    energy: f32,
    tunnel: Tunnel,
}

impl Show {
    pub(super) fn envelope(&mut self, position: f64, duration: f64, levels: [f32; 2]) {
        let intro = (position / 2.).clamp(0., 1.);
        let outro = if duration > 0. {
            ((duration - position) / 3.).clamp(0., 1.)
        } else {
            1.
        };
        // The cathedral already responds locally to four independent bands.
        // A master volume multiplier would relight the opposite aisle.
        let volume = if self.style.gothic {
            0.8
        } else {
            (levels[0] + levels[1]) * 0.5
        };
        self.envelope = Some((0.3 + 0.7 * intro.min(outro) as f32) * (0.42 + 0.58 * volume));
    }

    fn next_scenery(&mut self, calm: bool, energetic: bool) -> Background {
        // Draw without replacement within the currently compatible repertoire.
        let mut available = 0u32;
        for &scene in self.style.scenes() {
            if scene != Background::Drones
                && (self.style.selection.main.is_some() || scene.eligible(calm, energetic))
                && !(self.style.settings.gentle
                    && matches!(
                        scene,
                        Background::Lightning
                            | Background::Fireworks
                            | Background::Warp
                            | Background::Vortex
                            | Background::Kaleidoscope
                            | Background::Comets
                    ))
                && scene != self.background.current
                && scene != self.background.previous
            {
                available |= 1 << scene as u32;
            }
        }
        if available & !self.seen == 0 {
            self.seen = 0;
        }
        available &= !self.seen;
        let index = random_index(available.count_ones() as usize);
        let next = Background::ALL
            .into_iter()
            .filter(|scene| available & (1 << *scene as u32) != 0)
            .nth(index)
            .unwrap();
        self.seen |= 1 << next as u32;
        next
    }

    pub(super) fn advance(
        &mut self,
        version: u64,
        position: f64,
        levels: [f32; 2],
        lights: Lights,
    ) {
        use Background::*;
        use Lighting::*;
        let key = (self.style.selection.main, self.style.settings.gentle);
        let theme_changed = self.program_key.is_some_and(|old| old != key)
            || (self.program_key.is_none() && key.0.is_some());
        self.program_key = Some(key);
        let changed = theme_changed || self.tunnel.clock.is_some_and(|(track, _)| track != version);
        if self.tunnel.clock.is_none_or(|(track, _)| track != version) {
            self.cast.change();
        }
        let dt = self.tunnel.advance(version, position, levels, lights);
        if changed {
            self.energy = 0.4;
            self.daylight = Default::default();
        }
        let (levels, lights) = if self.style.gothic {
            self.daylight.advance(dt, levels, lights);
            (self.daylight.levels, self.daylight.lights)
        } else {
            (levels, lights)
        };
        // Lamps and daylight ease into a change in energy, unlike the fast stage lights.
        let target = (levels[0] + levels[1]) * 0.35 + lights.pulse * 0.3;
        let tau = if target > self.warmth { 0.13 } else { 0.42 };
        if changed {
            self.warmth = target;
        }
        self.warmth += (target - self.warmth) * (1. - (-dt / tau).exp());
        self.energy += (lights.drive - self.energy) * (1.0 - (-dt / 3.0).exp());
        let blend = if changed || self.background.duration == 0.0 {
            1.0
        } else {
            1.0 - (-dt * 1.6).exp()
        };
        self.rock += (f32::from(self.style.rock) - self.rock) * blend;
        self.dance += (f32::from(self.style.dance) - self.dance) * blend;
        self.gothic += (f32::from(self.style.gothic) - self.gothic) * blend;
        let bpm = if self.style.bpm > 0.0 {
            self.style.bpm
        } else {
            80.0 + lights.drive * 55.0
        };
        let speed = if self.style.settings.gentle { 0.45 } else { 1. };
        self.seconds += dt;
        let jets_enabled = matches!(self.style.selection.main, Some(Theme::Rock | Theme::Metal))
            && !self.style.settings.gentle;
        if changed || !jets_enabled {
            self.jets = Default::default();
        }
        if jets_enabled {
            self.jets.advance(dt, lights.pulse, lights.drive);
        }
        self.beats += speed * dt * bpm / 60.0;
        if changed {
            self.groove = Default::default();
        }
        // A regular kick on alternate beats is still aligned to the song.
        // Keep its precise timing without halving the choreography.
        let dance_bpm = match lights.kick_bpm {
            Some(kick) if self.style.bpm > 0. && (2. * kick - bpm).abs() <= bpm * 0.045 => {
                2. * kick
            }
            Some(kick) => kick,
            None => bpm,
        };
        self.groove
            .advance(dt, speed * dance_bpm, lights.pulse, lights.bass);
        self.motion += speed
            * dt
            * (0.45 + lights.drive * 0.85)
            * (bpm / 110.0).clamp(0.7, 1.4)
            * (1.0 - self.gothic * 0.55);
        let calm = bpm < 90.0 || (self.energy < 0.28 && bpm < 120.0);
        let energetic = !calm && (self.energy > 0.6 || bpm >= 125.0);
        let lights = if calm {
            [Aurora, Concert, Jets]
        } else if energetic {
            [Jets, Concert, Aurora]
        } else {
            [Concert, Jets, Aurora]
        };
        let first = self.background.duration == 0.0;
        if first || changed {
            self.club_offset = random_index(club::LOOKS);
        }
        self.background.elapsed += dt;
        if first || changed || self.background.elapsed >= self.background.duration {
            if first {
                self.program = random_index(swarm::PROGRAMS);
                self.scenes_before_flight = 1 + random_index(2);
            }
            // Keep the longer drone shows in regular rotation as the catalogue grows.
            let next = if self.scenes_before_flight == 0
                && !self.style.gentle()
                && (first || self.background.current != Drones)
            {
                self.flight = 0.;
                self.program = (self.program + 1) % swarm::PROGRAMS;
                self.scenes_before_flight = 2 + random_index(2);
                Drones
            } else {
                self.scenes_before_flight = self.scenes_before_flight.saturating_sub(1);
                self.next_scenery(calm, energetic)
            };
            self.background = Cycle {
                previous: if first || theme_changed {
                    next
                } else {
                    self.background.current
                },
                current: next,
                elapsed: 0.,
                duration: if next == Drones {
                    swarm::SHOW_SECONDS
                } else {
                    (39.0 + random_index(13) as f32) * AMBIENCE_HOLD
                },
            };
        }
        // Light intensity can follow the music without speeding up the flight.
        self.flight += dt;
        self.lighting.advance(dt, changed, 21.0, lights);
        self.spots
            .advance_spots(dt, changed, self.energy, self.style.gentle());
    }
}

const RINGS: usize = 18;
const SAMPLES: usize = 24;

#[derive(Clone, Copy, Default)]
struct Tunnel {
    clock: Option<(u64, f64)>,
    sample_time: f64,
    recent: [f32; SAMPLES],
    waves: [[f32; SAMPLES]; RINGS],
    travel: f32,
}

impl Tunnel {
    fn advance(&mut self, version: u64, position: f64, levels: [f32; 2], lights: Lights) -> f32 {
        let dt = match self.clock {
            // Small corrections from the output clock are not backward seeks.
            Some((track, last)) if track == version && (0.0..0.1).contains(&(last - position)) => {
                return 0.0;
            }
            Some((track, last)) if track == version && (0.0..=0.5).contains(&(position - last)) => {
                position - last
            }
            _ => {
                *self = Self::default();
                0.0
            }
        };
        self.clock = Some((version, position));
        // Sample the signal envelope at a fixed interval, independent of repaint frequency.
        self.sample_time += dt;
        while self.sample_time >= 0.02 {
            self.sample_time -= 0.02;
            self.recent.rotate_right(1);
            self.recent[0] =
                (levels[0] + levels[1]) * 0.35 + lights.pulse * 0.2 + lights.sparkle * 0.1;
        }
        // Each wave keeps its contour from the vanishing point to the viewer.
        self.travel += dt as f32 * (1.45 + 2.25 * lights.drive);
        while self.travel >= 1.0 {
            self.travel -= 1.0;
            self.waves.rotate_right(1);
            self.waves[0] = self.recent;
        }
        dt as f32
    }
}

// Keep the vanishing line independent of the window chrome and side lights.
fn zones(bounds: Rect) -> (Rect, Rect) {
    let horizon = bounds.bottom() - bounds.height() / 3.0;
    let mut sky = bounds;
    sky.min.y += 122.0_f32.min(bounds.height() * 0.25);
    sky.max.y = horizon;
    let mut floor = bounds;
    floor.min.y = horizon;
    (sky, floor)
}

// Horizontal coordinate relative to the centre. Blend the two channels
// near the middle so a moving light never jumps between meters.
fn stereo_level(x: f32, levels: [f32; 2]) -> f32 {
    egui::lerp(levels[0]..=levels[1], (0.5 + x * 2.5).clamp(0., 1.))
}

// Preserve the lighting mix on mono recordings. Let a panned instrument
// stand out on its own side without blacking out the other side.
fn stereo_gain(x: f32, levels: [f32; 2]) -> f32 {
    let contrast = stereo_level(x, levels) - stereo_level(-x, levels);
    1. + contrast * if contrast < 0. { 0.64 } else { 0.20 }
}

// Keep beam and smoke colors in phase as the lighting programme changes.
fn rock_color(beat: f32, side: usize) -> Color32 {
    let phase = beat * std::f32::consts::TAU / 32. + side as f32 * 2.35;
    let base = Color32::from_rgb(255, 97, 36)
        .lerp_to_gamma(Color32::from_rgb(195, 56, 255), 0.5 + 0.5 * phase.sin());
    base.lerp_to_gamma(Color32::from_rgb(37, 192, 255), 0.5 + 0.5 * phase.cos())
}

// Keep the castle and lighting trusses clear of the title's dimming gradient.
fn artwork_gain(theme: Theme, x: f32, instrumental: f32, shade: f32) -> f32 {
    let gain = backdrop_gain(x, instrumental);
    let edge = ((x.abs() - 0.35) * 3.).clamp(0., 1.);
    match theme {
        Theme::Cinema => (0.28 + 0.72 * gain) * shade.max(0.52 + 0.46 * edge),
        Theme::Rock => gain * shade.max(0.32 + 0.51 * edge),
        _ => gain * shade,
    }
}

fn backdrop_gain(x: f32, instrumental: f32) -> f32 {
    let t = ((x.abs() - 0.42) / 0.28).clamp(0.0, 1.0);
    1.0 - 0.68 * (1.0 - instrumental) * (1.0 - t * t * (3.0 - 2.0 * t))
}

pub(super) fn release(ctx: &egui::Context, viewport: egui::ViewportId) {
    backdrop::release(ctx, viewport);
    atmosphere::release(ctx, viewport);
    dancers::release(ctx, viewport);
}

pub(super) fn paint_stage(ui: &Ui, bounds: Rect, colors: Palette, mut stage: Stage) {
    if stage.show.style.gothic {
        stage.levels = stage.show.daylight.levels;
        stage.lights = stage.show.daylight.lights;
    }
    let painter = ui.painter_at(bounds);
    let center = bounds.center() + egui::vec2(0.0, bounds.height() * 0.085);
    let axes = bounds.size() * 0.5;
    let lights = stage.lights;
    let (sky, floor) = zones(bounds);
    let style = stage.show.style;
    // Reserve the rig for the selected artwork while it decodes. Otherwise
    // unrelated laser sources would flash for a frame when changing tracks.
    let image = style.image();
    let illustrated = image.is_some();
    if let Some(theme) = image {
        backdrop::paint(ui, bounds, theme, &stage);
    } else if style.selection.main == Some(Theme::Rock) {
        atmosphere::smoke(ui, Theme::Rock, bounds, bounds, &stage, 1.);
    } else if stage.show.gothic > 0. {
        atmosphere::smoke(
            ui,
            Theme::Classical,
            bounds,
            bounds,
            &stage,
            stage.show.gothic,
        );
    }
    if image.is_none() && style.selection.main == Some(Theme::Metal) {
        atmosphere::smoke(ui, Theme::Metal, bounds, bounds, &stage, 1.);
        atmosphere::metal::paint(ui, bounds, bounds, &stage, 1., false);
    }
    let mut mesh = Mesh::default();
    let mut foreground = Mesh::default();
    let mut cues = Mesh::default();
    let club = club::Club::new(&stage, bounds);
    for (side, level) in stage.levels.into_iter().enumerate() {
        let sign = if side == 0 { -1.0 } else { 1.0 };
        let tint = stage.show.style.palette()[side];
        let gain =
            (0.53 + 0.28 * level + 0.12 * lights.pulse) * if colors.dark { 1.0 } else { 0.72 };
        if !illustrated {
            let edge = center + egui::vec2(sign * axes.x * 0.88, 0.0);
            halo(
                &mut mesh,
                edge,
                axes.x * 0.62,
                tint.gamma_multiply(0.13 * gain),
            );
        }
        let rig = Rig {
            center,
            axes,
            bounds,
            sky,
            floor,
            sign,
            tint,
            lights,
            show: &stage.show,
        };
        let background_start = mesh.vertices.len();
        if !illustrated {
            rig.set(&mut mesh, gain * (1. - 0.70 * club.focus()));
        }
        let mut swarm = 0.0;
        for (scene, weight) in stage.show.background.layers() {
            if weight <= 0.0 {
                continue;
            }
            let strength =
                gain * weight * (1.0 - stage.show.gothic) * (1.0 - 0.48 * stage.show.rock);
            let strength = if illustrated {
                strength * 0.36
            } else {
                strength
            };
            if strength <= 0.0 {
                continue;
            }
            match scene {
                Background::Tunnel => rig.tunnel(&mut mesh, strength),
                Background::Stars => rig.stars(&mut mesh, strength),
                Background::Silk => rig.silk(&mut mesh, strength),
                Background::Galaxy if side == 0 => rig.galaxy(&mut mesh, strength),
                Background::Fireworks if side == 0 => rig.fireworks(&mut mesh, strength),
                Background::Galaxy | Background::Fireworks => {}
                Background::Drones => {
                    // The swarm spans both channels and has its own per-drone gain.
                    swarm = weight
                        * if colors.dark { 1. } else { 0.72 }
                        * if illustrated { 0.58 } else { 1. };
                }
                scene if side == 0 => rig.scene(&mut mesh, scene, strength),
                _ => {}
            }
        }
        // A soft edge keeps the tunnel and stars clear of the floor.
        for vertex in &mut mesh.vertices[background_start..] {
            let fade = ((sky.bottom() - vertex.pos.y) / (sky.height() * 0.18)).clamp(0.0, 1.0);
            vertex.color = vertex.color.gamma_multiply(fade);
        }
        if !illustrated && stage.show.gothic < 0.999 && stage.show.dance < 0.999 {
            rig.grid(&mut mesh, gain * (1.0 - stage.show.gothic));
        }
        if side == 0 && stage.show.dance > 0.001 {
            let floor_gain =
                (0.87 + (stage.levels[0] + stage.levels[1]) * 0.065) * stage.show.dance;
            rig.floor(&mut mesh, floor_gain);
        }
        if side == 1 && !illustrated && style.selection.main == Some(Theme::Disco) {
            disco::paint(
                &mut mesh,
                sky,
                stage.show.beats,
                lights.pulse,
                1. - club.drones,
            );
        }
        // Draw the whole swarm in depth order above both halves of the floor.
        if side == 1 && swarm > 0.0 {
            rig.swarm(&mut mesh, swarm, stage.levels);
        }
        if stage.show.gothic > 0.0 && !illustrated {
            rig.cathedral(
                &mut mesh,
                stage.show.gothic * if colors.dark { 0.83 } else { 0.60 },
            );
        }
        // Span both halves after the backdrop, so crossing shafts stay in front.
        if side == 1 && stage.show.rock > 0.001 && !illustrated {
            for sign in [-1., 1.] {
                Rig { sign, ..rig }.arena(&mut mesh, stage.show.rock * club.legacy());
            }
        }
        // Fade only the central backdrop. Leave the outer 15% on each side unchanged.
        if stage.instrumental < 1.0 {
            for vertex in &mut mesh.vertices[background_start..] {
                let x = (vertex.pos.x - center.x).abs() / axes.x;
                vertex.color = vertex
                    .color
                    .gamma_multiply(backdrop_gain(x, stage.instrumental));
            }
        }
        if !illustrated && !style.gothic {
            let gain = gain * club.legacy();
            let mut concert = 0.0;
            for (scene, weight) in stage.show.lighting.layers() {
                if weight <= 0.0 {
                    continue;
                }
                match scene {
                    Lighting::Jets => {}
                    Lighting::Concert => concert += weight,
                    Lighting::Aurora => rig.aurora(&mut foreground, gain * weight),
                }
            }
            let power = (0.07 + level * (0.17 + 0.14 * lights.drive) + lights.pulse * 0.82)
                .min(1.0)
                * if colors.dark { 1.0 } else { 0.72 };
            for (spots, weight) in stage.show.spots.layers() {
                if weight > 0.0 {
                    rig.spotlights(
                        &mut foreground,
                        spots,
                        gain * weight * (1.0 - 0.8 * stage.show.rock),
                        concert,
                    );
                }
            }
            rig.jets(&mut foreground, power * club.legacy());
        }
        if stage.entry > 0.0 {
            let target = center + egui::vec2(sign * axes.x * (0.91 - 0.19 * stage.entry), 0.0);
            let cue = Color32::from_rgb(255, 227, 160).gamma_multiply(stage.entry);
            halo(&mut cues, target, bounds.width() * 0.025, cue);
            halo(
                &mut cues,
                target,
                5.0,
                Color32::WHITE.gamma_multiply(stage.entry),
            );
        }
    }
    let intensity = f32::from(style.settings.intensity.min(100)) / 100.;
    let power = intensity * stage.show.envelope.unwrap_or(1.);
    if club.active() && power > 0. {
        club.paint(&mut foreground);
    }
    let beams = if style.gentle() { 0.32 } else { 1. };
    for (layer, gain) in [(&mut mesh, power), (&mut foreground, power * beams)] {
        if gain != 1. {
            for vertex in &mut layer.vertices {
                vertex.color = vertex.color.gamma_multiply(gain);
            }
        }
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
    if !foreground.is_empty() {
        painter.add(Shape::mesh(foreground));
    }
    if club.active() && intensity > 0. {
        // Energy controls movement. The light envelope must not blink the crowd.
        club.audience(ui, 0.90 * intensity);
    }
    if !cues.is_empty() {
        painter.add(Shape::mesh(cues));
    }
}

// Sample a ribbon along its length (0..1) and across its width (-1..1).
fn strip(mesh: &mut Mesh, rows: u32, cols: u32, sample: impl Fn(f32, f32) -> (Pos2, Color32)) {
    for row in 0..=rows {
        for col in 0..=cols {
            let (point, color) =
                sample(row as f32 / rows as f32, 2. * col as f32 / cols as f32 - 1.);
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(point, color);
            if row > 0 && col > 0 {
                mesh.add_triangle(i - cols - 2, i - cols - 1, i);
                mesh.add_triangle(i - cols - 2, i, i - 1);
            }
        }
    }
}

fn halo(mesh: &mut Mesh, center: Pos2, radius: f32, color: Color32) {
    // All halos share the same two unit circles, including the closing vertex.
    static CIRCLE: std::sync::LazyLock<[Vec2; 33]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| Vec2::angled(i as f32 * std::f32::consts::TAU / 32.))
    });
    let step = if radius < 5.0 { 4 } else { 1 };
    let start = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, color);
    for &offset in CIRCLE.iter().step_by(step) {
        mesh.colored_vertex(center + radius * offset, Color32::TRANSPARENT);
    }
    for segment in 1..=32 / step as u32 {
        mesh.add_triangle(start, start + segment, start + segment + 1);
    }
}

struct Rig<'a> {
    center: Pos2,
    axes: Vec2,
    bounds: Rect,
    sky: Rect,
    floor: Rect,
    sign: f32,
    tint: Color32,
    lights: Lights,
    show: &'a Show,
}

impl Rig<'_> {
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.center + self.axes * egui::vec2(self.sign * x, y)
    }

    fn tunnel(&self, mesh: &mut Mesh, gain: f32) {
        let Self {
            sign,
            tint,
            lights,
            bounds,
            ..
        } = *self;
        let center = self.sky.center();
        let axes = self.sky.size() * 0.5;
        let violet = Color32::from_rgb(157, 125, 244);
        for (index, wave) in self.show.tunnel.waves.iter().enumerate() {
            let depth = (index as f32 + self.show.tunnel.travel) / RINGS as f32;
            // Perspective makes contours separate and accelerate as they approach.
            let radius = (0.24 + 0.004 * lights.pulse) / (1.0 - 0.86 * depth);
            let fade = (depth * 5.0).min(1.0) * ((1.0 - depth) * 11.0).min(1.0);
            let mean = wave.iter().sum::<f32>() / SAMPLES as f32;
            let phase = (index as f32 + self.show.tunnel.travel) * 0.46;
            let tint = violet.lerp_to_gamma(tint, 0.58 + 0.28 * phase.sin());
            const STEPS: usize = (SAMPLES - 1) * 4;
            for step in 0..=STEPS {
                let t = step as f32 / STEPS as f32;
                let angle = (t - 0.5) * std::f32::consts::PI;
                let (y, x) = angle.sin_cos();
                let direction = egui::vec2(sign * x, y);
                let sample = (step / 4).min(SAMPLES - 2);
                let u = (step - sample * 4) as f32 * 0.25;
                let signal = egui::lerp(wave[sample]..=wave[sample + 1], u * u * (3.0 - 2.0 * u));
                let ripple = (signal - mean) * 0.24
                    + 0.034 * (angle * 5.0 + phase).sin()
                    + 0.016 * (angle * 9.0 - phase).cos();
                let offset = direction * axes * (radius * (1.0 + ripple));
                let point = center + offset;
                // Keep the text column and the transport controls quiet, with no hard border.
                let header = ((point.y - bounds.top() - 80.0) / 90.0).clamp(0.0, 1.0);
                let opacity = gain * fade * header * (0.7 + 0.3 * signal);
                let width = 1.70 + 0.72 * depth + 0.25 * lights.sparkle;
                let base = mesh.vertices.len() as u32;
                for (col, (distance, alpha)) in [
                    (-5.0, 0.0),
                    (-1.0, 0.16),
                    (0.0, 1.0),
                    (1.0, 0.16),
                    (5.0, 0.0),
                ]
                .into_iter()
                .enumerate()
                {
                    mesh.colored_vertex(
                        point + direction * (distance * width),
                        tint.gamma_multiply(opacity * alpha),
                    );
                    if step > 0 && col > 0 {
                        let i = base + col as u32;
                        mesh.add_triangle(i - 6, i - 5, i);
                        mesh.add_triangle(i - 6, i, i - 1);
                    }
                }
            }
        }
    }

    fn stars(&self, mesh: &mut Mesh, gain: f32) {
        let project =
            |x, y| self.sky.center() + self.sky.size() * egui::vec2(self.sign * x, y) * 0.5;
        for i in 0..180 {
            let seed = i as f32 + 0.37 * self.sign;
            let angle = (seed * 2.4).sin() * 1.55;
            let t = (seed * 0.618 + 1.0 + self.show.motion * 0.22).fract();
            let radius = 0.065 + t * t * 1.35;
            let x = radius * angle.cos();
            let y = radius * angle.sin();
            let point = project(x, y);
            let fade = ((point.y - self.bounds.top() - 85.0) / 80.0).clamp(0.0, 1.0);
            let tint = self
                .tint
                .lerp_to_gamma(Color32::WHITE, 0.5 + 0.4 * seed.sin());
            let intensity = gain * fade * (t * 4.0).min(1.0);
            halo(
                mesh,
                point,
                1.0 + t * (2.5 + self.lights.sparkle * 1.5),
                tint.gamma_multiply(intensity),
            );
            beam(
                mesh,
                point,
                project(x * (1.0 - 0.09 * t), y * (1.0 - 0.09 * t)),
                0.5,
                tint.gamma_multiply(intensity * 0.62),
            );
        }
    }

    fn ground(&self, x: f32, depth: f32) -> Pos2 {
        egui::pos2(
            self.center.x + self.sign * self.axes.x * x,
            self.floor.top() + depth * self.floor.height(),
        )
    }

    fn grid(&self, mesh: &mut Mesh, gain: f32) {
        let purple = Color32::from_rgb(179, 86, 255);
        let intensity = gain * 0.65 * (1.0 - self.show.dance);
        for i in 0..16 {
            let t = (i as f32 + (self.show.motion * 2.0).fract()) / 16.0;
            let depth = t * t;
            let y = depth;
            let color = purple.lerp_to_gamma(self.tint, depth);
            line(
                mesh,
                self.ground(0.0, y),
                self.ground(1.0, y),
                0.65 + depth,
                color.gamma_multiply(intensity * t),
            );
            let x = i as f32 / 15.0;
            line(
                mesh,
                self.ground(0.0, 0.0),
                self.ground(x * 2.0, 1.0),
                0.8,
                self.tint.gamma_multiply(intensity * 0.46),
            );
        }
    }

    fn aurora(&self, mesh: &mut Mesh, gain: f32) {
        let mint = Color32::from_rgb(71, 243, 167);
        for i in 0..84 {
            let t = i as f32 / 83.0;
            let phase = self.show.motion + self.sign * 0.7;
            let x = 0.46 + t * 0.59;
            let y = -0.02 + 0.14 * (t * 7.0 + phase).sin() + 0.06 * (t * 16.0 - phase).sin();
            let tint = mint.lerp_to_gamma(self.tint, t);
            let alpha = gain
                * (t * std::f32::consts::PI).sin().max(0.0)
                * (0.18 + 0.06 * self.lights.sparkle);
            beam(
                mesh,
                self.point(x, y),
                self.point(x - 0.11, y - 0.82),
                self.axes.x * 0.023,
                tint.gamma_multiply(alpha),
            );
        }
    }

    fn jets(&self, mesh: &mut Mesh, power: f32) {
        let Lights {
            pulse,
            drive,
            sparkle,
            ..
        } = self.lights;
        let source = egui::pos2(
            self.point(0.904 + 0.052 * self.show.rock, 0.0).x,
            self.bounds.bottom() + spots::OUTSET,
        );
        let neon = if self.sign < 0.0 {
            Color32::from_rgb(20, 242, 255)
        } else {
            Color32::from_rgb(255, 39, 188)
        };
        let warm = if self.sign < 0.0 {
            Color32::from_rgb(255, 157, 92)
        } else {
            Color32::from_rgb(234, 117, 166)
        };
        let violet = Color32::from_rgb(141, 84, 255);
        let mut tint = warm
            .lerp_to_gamma(violet, (drive * 2.0).min(1.0))
            .lerp_to_gamma(neon, (drive * 2.0 - 0.8).clamp(0.0, 1.0));
        if self.show.style.selection.main.is_some() {
            tint = tint.lerp_to_gamma(self.tint, 0.78);
        }
        let phase = self.show.motion + self.sign * 0.32;
        halo(
            mesh,
            self.point(0.89, 0.37),
            self.bounds.height().min(self.bounds.width() * 0.42) * 0.63,
            tint.gamma_multiply(0.46 * power),
        );
        for ray in -2..=2 {
            let x = 0.83 + 0.045 * self.show.rock - 0.088 * phase.sin()
                + ray as f32 * (0.048 + 0.024 * drive + 0.095 * pulse);
            let end = self.point(x, -0.60 - 0.32 * drive - 0.52 * pulse);
            let color = if ray % 2 == 0 {
                tint
            } else {
                violet.lerp_to_gamma(neon, drive * drive)
            };
            beam(
                mesh,
                source,
                end,
                self.axes.x * (0.094 - 0.05 * drive),
                color.gamma_multiply(power * 0.74),
            );
            if drive > 0.2 || pulse > 0.01 {
                beam(
                    mesh,
                    source,
                    end,
                    self.axes.x * (0.004 + 0.006 * pulse),
                    neon.lerp_to_gamma(Color32::WHITE, pulse * 0.62)
                        .gamma_multiply(power * (drive * drive + pulse).min(1.0)),
                );
            }
        }
        let jet = pulse.sqrt();
        beam(
            mesh,
            source,
            self.point(0.874, 0.71 - 1.8 * jet),
            self.axes.x * 0.104,
            neon.lerp_to_gamma(Color32::WHITE, 0.48)
                .gamma_multiply(jet * power),
        );
        for i in 0..24 {
            let seed = i as f32 * 2.4 + self.sign;
            let y = (i as f32 * 0.618 + self.show.motion * 0.12).fract();
            let x = 0.846 + 0.114 * (seed + y * 3.0).sin();
            let glow = (y * std::f32::consts::PI).sin() * power * (0.22 + sparkle);
            halo(
                mesh,
                self.point(x, 0.75 - y * 1.68),
                1.6 + sparkle * 2.6,
                Color32::WHITE.gamma_multiply(glow.min(1.0)),
            );
        }
    }
}

fn line(mesh: &mut Mesh, start: Pos2, end: Pos2, width: f32, color: Color32) {
    let n = (end - start).normalized().rot90() * width;
    // Sample the central fade along long grid lines as well as at their ends.
    let segments = ((end.x - start.x).abs() / 24.0).ceil().max(1.0) as u32;
    for step in 0..=segments {
        let p = start + (end - start) * (step as f32 / segments as f32);
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(p - n, color);
        mesh.colored_vertex(p + n, color);
        if step > 0 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
}

fn beam(mesh: &mut Mesh, source: Pos2, end: Pos2, width: f32, color: Color32) {
    let axis = end - source;
    let normal = axis.normalized().rot90();
    for (row, (t, alpha)) in [(0.0, 1.0), (0.32, 0.76), (0.77, 0.35), (1.0, 0.0)]
        .into_iter()
        .enumerate()
    {
        let center = source + axis * t;
        for (col, (offset, gain)) in [
            (-1.0, 0.0),
            (-0.4, 0.45),
            (0.0, 1.0),
            (0.4, 0.45),
            (1.0, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(
                center + normal * ((1.5 + width * t) * offset),
                color.gamma_multiply(alpha * gain),
            );
            if row > 0 && col > 0 {
                mesh.add_triangle(i - 6, i - 5, i);
                mesh.add_triangle(i - 6, i, i - 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_scenes_preserve_beats_and_three_second_fades() {
        let mut show = Show::default();
        show.style.selection.main = Some(Theme::Disco);
        show.style.bpm = 120.;
        show.advance(1, 0., [0.6; 2], Lights::default());
        let start = show.background.current;
        let duration = show.background.duration;
        assert!((117.0..=153.0).contains(&duration));
        assert!((63.0..=99.0).contains(&show.lighting.duration));
        assert!((27.0..=69.0).contains(&show.spots.duration));
        for frame in 1..(duration as usize * 16) {
            show.advance(1, frame as f64 / 16., [0.6; 2], Lights::default());
            assert_eq!(show.background.current, start);
            assert_eq!(show.beats, frame as f32 / 8.);
        }
        for frame in 0..=24 {
            show.advance(
                1,
                duration as f64 + frame as f64 / 16.,
                [0.6; 2],
                Lights::default(),
            );
        }
        assert_ne!(show.background.current, start);
        assert_eq!(show.background.layers()[0], (start, 0.5));
    }

    #[test]
    fn all_themes_rotate_with_and_without_fast_effects() {
        let mut show = Show::default();
        for &theme in Theme::ALL {
            for gentle in [true, false] {
                show.style.selection.main = Some(theme);
                show.style.settings.gentle = gentle;
                for track in 0..30 {
                    show.advance(track, 0., [0.8; 2], Lights::default());
                    let scene = show.background.current;
                    assert!(scene == Background::Drones || show.style.scenes().contains(&scene));
                    if gentle {
                        assert!(!matches!(
                            scene,
                            Background::Lightning | Background::Warp | Background::Fireworks
                        ));
                    }
                }
            }
        }
    }

    #[test]
    fn floor_occupies_bottom_third_and_sky_clears_the_controls() {
        for size in [egui::vec2(790.0, 490.0), egui::vec2(1920.0, 1080.0)] {
            let bounds = Rect::from_min_size(egui::pos2(37.0, 54.0), size);
            let (sky, floor) = zones(bounds);
            assert!((floor.height() - size.y / 3.0).abs() < 0.01);
            assert_eq!(floor.bottom(), bounds.bottom());
            assert_eq!(sky.bottom(), floor.top());
            assert!(sky.top() >= bounds.top() + 120.0);
            assert!(sky.center().y < bounds.center().y);
        }
    }

    #[test]
    fn all_scenes_and_flights_are_reachable_in_rotation() {
        let mut seen = Vec::new();
        for bpm in [78., 112., 144.] {
            let mut show = Show::default();
            show.style.bpm = bpm;
            let mut flights = Vec::new();
            for track in 0..72 {
                show.advance(track, 0., [0.4; 2], Lights::default());
                let scene = show.background.current;
                assert!(scene.eligible(bpm < 90., bpm >= 125.));
                if !seen.contains(&scene) {
                    seen.push(scene);
                }
                if scene == Background::Drones && flights.len() < swarm::PROGRAMS {
                    assert!(!flights.contains(&show.program));
                    flights.push(show.program);
                }
            }
            assert_eq!(flights.len(), swarm::PROGRAMS);
        }
        assert_eq!(seen.len(), 24);
    }

    #[test]
    fn drone_interval_survives_changes_of_theme() {
        let mut show = Show::default();
        let mut gap = 0;
        let mut flights = 0;
        for track in 0..48 {
            show.style.selection.main = Some(if track % 2 == 0 {
                Theme::Techno
            } else {
                Theme::Disco
            });
            show.advance(track, 0., [0.6; 2], Lights::default());
            if show.background.current == Background::Drones {
                let range = if flights == 0 { 1..=2 } else { 2..=3 };
                assert!(range.contains(&gap));
                flights += 1;
                gap = 0;
            } else {
                gap += 1;
            }
        }
        assert!(flights >= 12);
    }

    #[test]
    fn slow_songs_avoid_fireworks_and_back_to_back_repeats() {
        let mut show = Show::default();
        show.style.bpm = 76.0;
        show.advance(0, 0., [0.4; 2], Lights::default());
        for track in 1..=64 {
            let old = show.background;
            show.advance(track, 0., [0.4; 2], Lights::default());
            assert_ne!(show.background.current, Background::Fireworks);
            assert_ne!(show.background.current, old.current);
            assert_ne!(show.background.current, old.previous);
        }
    }

    #[test]
    fn drone_flight_keeps_real_time_at_any_tempo() {
        let mut show = Show::default();
        show.background.duration = swarm::SHOW_SECONDS;
        for tick in 0..(swarm::SHOW_SECONDS as usize * 4) {
            let time = tick as f64 / 4.0;
            show.advance(
                1,
                time,
                [0.6; 2],
                Lights {
                    drive: if tick < 350 { 1.0 } else { 0.0 },
                    ..Default::default()
                },
            );
            assert_eq!(show.flight, time as f32);
            assert_eq!(show.background.current, Background::Drones);
        }
        show.advance(1, swarm::SHOW_SECONDS as f64, [0.6; 2], Lights::default());
        assert_ne!(show.background.current, Background::Drones);
    }

    #[test]
    fn wave_motion_follows_playback_and_survives_clock_corrections() {
        let mut show = Show::default();
        show.background.duration = swarm::SHOW_SECONDS;
        let lights = Lights {
            drive: 1.0,
            bpm: 140.0,
            pulse: 0.6,
            sparkle: 0.5,
            ..Default::default()
        };
        for tick in 0..=50 {
            show.advance(1, tick as f64 / 100.0, [0.6; 2], lights);
        }
        let wave = show.tunnel.waves[0];
        assert!(wave[0] > 0.5);
        let travel = show.tunnel.travel;
        for pos in [0.5, 0.49, 0.5] {
            show.advance(1, pos, [0.0; 2], Lights::default());
            assert_eq!(show.tunnel.travel, travel);
        }
        show.advance(1, 0.7, [0.0; 2], lights);
        assert_eq!(show.tunnel.waves[1], wave);
        show.advance(1, 20.0, [0.0; 2], lights);
        assert_eq!(show.tunnel.waves, [[0.0; SAMPLES]; RINGS]);
        show.advance(2, 0.0, [0.0; 2], lights);
        assert_ne!(show.background.current, Background::Drones);
        assert_ne!(show.lighting.current, Lighting::Jets);
        assert_eq!(show.background.layers()[0], (Background::Drones, 1.0));
    }

    #[test]
    fn cathedral_light_swells_and_lingers_across_beats() {
        let mut show = Show::default();
        show.style.gothic = true;
        show.style.selection.main = Some(Theme::Classical);
        let loud = Lights {
            pulse: 1.,
            sparkle: 1.,
            drive: 1.,
            ..Default::default()
        };
        show.advance(1, 0., [1., 0.], loud);
        show.advance(1, 0.1, [1., 0.], loud);
        assert!((0.19..0.23).contains(&show.daylight.lights.pulse));
        for frame in 2..=32 {
            show.advance(1, frame as f64 / 10., [1., 0.], loud);
        }
        assert!((0.99..1.0).contains(&show.daylight.levels[0]));
        assert_eq!(show.daylight.levels[1], 0.);
        show.advance(1, 3.2, [0.; 2], Lights::default());
        let peak = show.daylight.lights.sparkle;
        for frame in 33..=64 {
            show.advance(1, frame as f64 / 10., [0.; 2], Lights::default());
        }
        assert!((0.06..0.08).contains(&(show.daylight.lights.sparkle / peak)));
        show.advance(2, 0., [0.; 2], Lights::default());
        assert_eq!(show.daylight.levels, [0.; 2]);
    }

    #[test]
    fn style_respects_genre_era_and_tempo() {
        let lights = Lights {
            drive: 0.9,
            bpm: 142.0,
            ..Default::default()
        };
        let mut tags = MusicTags {
            genre: "Musique classique / Opéra".into(),
            year: Some(1974),
            bpm: None,
        };
        let classical = Style::for_track(&tags, None, lights);
        assert!(classical.gothic && !classical.dance);
        for genre in [
            "Hard Rock",
            "Pop/Rock",
            "Métal symphonique",
            "Metalcore",
            "Post-punk",
            "Grunge",
            "Krautrock",
        ] {
            tags.genre = genre.into();
            let style = Style::for_track(&tags, None, lights);
            assert!(style.rock && !style.gothic && !style.dance, "{genre}");
        }
        tags.genre = "Disco".into();
        let disco = Style::for_track(&tags, None, lights);
        assert!(disco.dance && !disco.gothic);
        tags.year = Some(1989);
        let neon = Style::for_track(&tags, None, lights);
        assert_ne!(neon.palette(), disco.palette());
        tags.year = Some(2024);
        assert_ne!(
            neon.palette(),
            Style::for_track(&tags, None, lights).palette()
        );
        tags.genre = "Pop".into();
        tags.bpm = Some(78.0);
        let slow = Style::for_track(&tags, None, lights);
        assert!(!slow.dance && slow.bpm == 78.0);
        assert_eq!(Style::for_track(&tags, Some(124.0), lights).bpm, 124.0);
        tags.bpm = None;
        assert!(Style::for_track(&tags, None, lights).dance);
        assert!(!Style::for_track(&MusicTags::default(), None, Lights::default()).dance);
    }

    #[test]
    fn bottom_lasers_keep_headroom_at_full_level() {
        let ctx = egui::Context::default();
        let render = |pulse| {
            let stage = Stage {
                levels: [1.; 2],
                lights: Lights {
                    drive: 1.,
                    pulse,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 560.));
            let out = ctx.run_ui(Default::default(), |ui| {
                paint_stage(ui, bounds, Palette::RUMBY, stage)
            });
            let lights = out
                .shapes
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.texture_id == egui::TextureId::default() => Some(m),
                    _ => None,
                })
                .unwrap();
            lights
                .vertices
                .iter()
                .filter(|v| v.pos.y > bounds.bottom())
                .map(|v| u64::from(v.color.a()))
                .sum::<u64>()
        };
        let steady = render(0.);
        assert!(steady > 0 && render(1.) > steady * 2);
    }

    #[test]
    fn each_combination_brightens_the_center_without_words() {
        let ctx = egui::Context::default();
        let render = |background, lighting, instrumental, dance, gothic, rock| {
            let mut stage = Stage {
                instrumental,
                levels: [0.8; 2],
                ..Default::default()
            };
            // Exercise the procedural fallback independently of the async image cache.
            stage.show.style.settings.mode = Mode::Procedural;
            stage.show.background.current = background;
            stage.show.flight = 21.0;
            stage.show.dance = dance;
            stage.show.gothic = gothic;
            stage.show.rock = rock;
            stage.show.lighting.current = lighting;
            stage.show.background.elapsed = 4.0;
            stage.show.lighting.elapsed = 4.0;
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 560.0));
            let out = ctx.run_ui(Default::default(), |ui| {
                paint_stage(ui, bounds, Palette::RUMBY, stage)
            });
            let mut intensity = 0u64;
            let mut sides = Vec::new();
            for shape in out.shapes {
                if let Shape::Mesh(mesh) = shape.shape {
                    assert!(mesh.is_valid());
                    // Compare the procedural lights independently of asynchronous texture loading.
                    if mesh.texture_id != egui::TextureId::default() {
                        continue;
                    }
                    for v in &mesh.vertices {
                        assert!(v.pos.is_finite());
                        if (v.pos.x - bounds.center().x).abs() >= 315.0 {
                            sides.push((v.pos, v.color));
                        }
                        if (v.pos.x - bounds.center().x).abs() < 130.0
                            && v.pos.y > 140.0
                            && v.pos.y < 560.0
                        {
                            intensity += u64::from(v.color.a());
                        }
                    }
                }
            }
            (intensity, sides)
        };
        for background in Background::ALL {
            for lighting in [Lighting::Jets, Lighting::Concert, Lighting::Aurora] {
                for (dance, gothic, rock) in
                    [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.), (0., 0., 1.)]
                {
                    let (subdued, sides) = render(background, lighting, 0.0, dance, gothic, rock);
                    let (bright, other_sides) =
                        render(background, lighting, 1.0, dance, gothic, rock);
                    assert!(!sides.is_empty() && sides == other_sides);
                    assert!(subdued > 0);
                    assert!(bright > subdued * 2);
                }
            }
        }
    }
}
