//! Silhouettes built in body space (100 units from sole to crown).
use super::super::{Quality, Theme};
use super::club::{Club, ease};
mod cast;
mod choreography;
mod motion;
#[cfg(test)]
mod preview;
mod roster;
mod steps;
#[cfg(test)]
mod tracks;
pub(super) use cast::Cast;
use cast::Pair;
use choreography::Steps;
use eframe::egui::{self, Color32, Mesh, Pos2, Vec2, vec2};
use roster::{Build, Hair, Outfit, Person};
use std::f32::consts::{PI, TAU};
use steps::Arm;
use vello_cpu::{
    RenderContext, RenderMode,
    color::AlphaColor,
    kurbo::{Affine, BezPath, Ellipse, Shape},
};

const ROWS: [usize; 3] = [8, 7, 2];
const COUNT: usize = ROWS[0] + ROWS[1] + ROWS[2];

// Render history belongs to this viewport, like its crowd texture. It never
// changes the music clock or the positions of feet and shoulders.
#[derive(Default)]
struct Gestures {
    seconds: Option<f32>,
    cast: Cast,
    arms: [[Arm; 2]; COUNT],
}

#[derive(PartialEq)]
struct CrowdFrame {
    tick: u32,
    quality: Quality,
    theme: Option<Theme>,
    cast: Cast,
    size: [u16; 2],
}

#[derive(Default)]
struct Crowd {
    last: Option<CrowdFrame>,
    texture: Option<egui::TextureHandle>,
    canvas: Option<RenderContext>,
    gestures: Gestures,
}

type SharedCrowd = std::sync::Arc<std::sync::Mutex<Crowd>>;

fn crowd_size(bounds: egui::Rect, scale: f32, limit: usize) -> [u16; 2] {
    // Use physical pixels on HiDPI screens, bounded by UHD and the GPU limit.
    let density = scale
        .min((limit.min(4096) as f32) / bounds.width())
        .min((limit.min(2160) as f32) / bounds.height());
    [bounds.width(), bounds.height()].map(|n| (n * density).round().max(1.) as u16)
}

fn crowd_id(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::new(("rumby-crowd", viewport))
}

pub(super) fn release(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.data_mut(|d| {
        d.remove::<SharedCrowd>(crowd_id(viewport));
    });
}

impl Club<'_> {
    pub(super) fn audience(&self, ui: &egui::Ui, power: f32) {
        if power <= 0. || !self.frame.is_positive() {
            return;
        }
        let ctx = ui.ctx();
        let key = crowd_id(ctx.viewport_id());
        let shared = ctx.data_mut(|d| d.get_temp_mut_or_default::<SharedCrowd>(key).clone());
        let mut cache = shared.lock().unwrap();
        let show = &self.stage.show;
        let quality = show.style.settings.quality;
        let size = crowd_size(
            self.crowd_bounds(),
            ctx.pixels_per_point(),
            ui.input(|i| i.max_texture_side),
        );
        let frame = CrowdFrame {
            tick: quality.crowd_tick(show.seconds),
            quality,
            cast: show.cast,
            theme: show.style.selection.main,
            size,
        };
        if cache.last.as_ref() != Some(&frame) {
            let image = self.render_crowd(size, &mut cache);
            let options = egui::TextureOptions::LINEAR;
            if let Some(texture) = &mut cache.texture {
                texture.set(image, options);
            } else {
                cache.texture = Some(ctx.load_texture("rumby-crowd", image, options));
            }
            cache.last = Some(frame);
        }
        let texture = cache.texture.as_ref().unwrap().id();
        drop(cache);
        // Apply opacity to the flattened crowd, including its rim light, once.
        // Narrow strips interpolate the lyric fade without touching the pixels.
        let mut mesh = Mesh::with_texture(texture);

        let bounds = self.crowd_bounds();
        let focus = 1. - self.stage.instrumental;
        let cols = if focus == 0. { 1 } else { 48 };
        for col in 0..cols {
            let u = |i| i as f32 / cols as f32;
            let uv = egui::Rect::from_min_max(egui::pos2(u(col), 0.), egui::pos2(u(col + 1), 1.));
            let rect = egui::Rect::from_min_max(
                bounds.lerp_inside(uv.min.to_vec2()),
                bounds.lerp_inside(uv.max.to_vec2()),
            );
            mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
        }
        for v in &mut mesh.vertices {
            // Keep feet and bodies visible in the pit. Only soften the upper
            // central area behind the words.
            let center = 1. - ease(((2. * v.uv.x - 1.).abs() - 0.36) / 0.38);
            let gain = 1. - focus * center * (0.90 - 0.64 * v.uv.y);
            v.color = Color32::from_white_alpha((255. * power * gain).round() as u8);
        }
        ui.painter_at(self.frame).add(egui::Shape::mesh(mesh));
    }

    fn crowd_bounds(&self) -> egui::Rect {
        let mut rect = self.frame;
        rect.min.y += rect.height() * 0.32;
        rect
    }

    #[cfg(test)]
    pub(super) fn audience_image(&self, pixels_per_point: f32) -> egui::ColorImage {
        self.render_crowd(
            crowd_size(self.crowd_bounds(), pixels_per_point, 4096),
            &mut Crowd::default(),
        )
    }

    fn render_crowd(&self, [w, h]: [u16; 2], cache: &mut Crowd) -> egui::ColorImage {
        let history = &mut cache.gestures;
        let now = self.stage.show.seconds;
        let cast = self.stage.show.cast;
        if history.cast != cast {
            history.cast = cast;
            history.seconds = None;
        }
        let dt = history
            .seconds
            .replace(now)
            .map(|last| now - last)
            .filter(|dt| *dt >= 0.);
        let mut people = history.arms.iter_mut().enumerate();
        let bounds = self.crowd_bounds();
        let density = w as f32 / bounds.width();
        if cache
            .canvas
            .as_ref()
            .is_none_or(|c| (c.width(), c.height()) != (w, h))
        {
            cache.canvas = Some(RenderContext::new(w, h));
        }
        let canvas = cache.canvas.as_mut().unwrap();
        canvas.reset();
        let mut image = egui::ColorImage::filled([w as usize, h as usize], Color32::TRANSPARENT);
        let groove = self.stage.show.groove;
        let beat = groove.motion;
        let frame_height = self.frame.height() * density;
        let steps = Steps::for_style(self.stage.show.style);
        let mut skin = Skin::default();

        // A permanent horseshoe leaves the middle clear above the dance floor.
        // The two close spectators frame the scene from the edges.
        for (row, count) in ROWS.into_iter().enumerate() {
            let seat = |column: usize| {
                let seed = (column + row * 23) as f32 * 2.39996;
                [-0.89, -0.77, -0.935][row]
                    + [0.255, 0.255, 1.87][row] * column as f32
                    + 0.024 * (seed * 2.7).sin()
            };
            for i in 0..count {
                let (index, arms) = people.next().unwrap();
                let person = cast.person(index);
                let seed = person.seed();
                let home = seat(i);
                let (from, pair) = cast.place(row, i, groove.floor.time(beat));
                let x = pair.map_or(seat(from), |p| {
                    egui::lerp(seat(from)..=seat(p.to), p.progress())
                });
                // Keep depth and scale with the person throughout a pass.
                let depth = if i.is_multiple_of(2) { -1. } else { 1. };
                let height = [0.213, 0.363, 0.72][row]
                    * (person.height as f32 / 100.)
                    * (0.89 + 0.20 * home.abs());
                let scale = height * frame_height / 100.;
                let y = [0.848, 0.941, 1.49][row]
                    + 0.009 * seed.cos()
                    + 0.015 * depth
                    + 0.030 * home * home;
                let base = ((self.at(x, y) - bounds.min) * density).to_pos2();
                let hue = self.colors[1].lerp_to_gamma(self.colors[0], ease(0.5 + 3. * x));
                let key = self.colors[2].lerp_to_gamma(hue, 0.54);
                let backlight = pair.map_or(0., |p| {
                    if p.toward > 0. {
                        0.15 * p.overlap()
                    } else {
                        0.
                    }
                });
                let shadow = Color32::from_rgb(6, 4, 14)
                    .lerp_to_gamma(hue, [0.19, 0.055, 0.01][row] + backlight);
                let rim = 0.40 + 0.24 * groove.accent + 0.14 * (seed + beat * PI / 2.).sin();
                let dancer = Dancer {
                    base,
                    scale,
                    person,
                    cue: cast.cue(index),
                    repeat_reach: groove.repeat_reach,
                    seed,
                    shadow,
                    rim: shadow.lerp_to_gamma(key.lerp_to_gamma(Color32::WHITE, 0.23), rim),
                    side: -home.signum(),
                    time: beat,
                    legs: row != 2,
                    steps,
                    pair,
                };
                if row == 1 {
                    canvas.set_transform(Affine::IDENTITY);
                    canvas.set_paint(AlphaColor::from_rgba8(0, 0, 0, 112));
                    canvas.fill_path(
                        &Ellipse::new(
                            (base.x as f64, base.y as f64),
                            (scale as f64 * 19., scale as f64 * 1.7),
                            0.,
                        )
                        .to_path(0.25),
                    );
                }
                let mut pose = dancer.pose(groove.bass, groove.accent);
                if let Some(p) = pair
                    && let Some(time) = p.travel()
                {
                    let distance = (seat(p.to) - seat(from)) * bounds.width() * density * 0.5;
                    pose.travel(time, distance / (cast::STRIDES * scale));
                }
                pose.limit_arms(dt, arms);
                dancer.draw(canvas, &mut skin, pose, groove.bass);
            }
        }
        canvas.flush();
        canvas.render_to_buffer(image.as_raw_mut(), w, h, RenderMode::OptimizeSpeed);
        image
    }
}

struct Dancer {
    base: Pos2,
    scale: f32,
    person: &'static Person,
    cue: usize,
    repeat_reach: bool,
    seed: f32,
    shadow: Color32,
    rim: Color32,
    side: f32,
    time: f32,
    legs: bool,
    steps: Steps,
    pair: Option<Pair>,
}

// The tempo clock alone doesn't tell us where the downbeat falls. Steer
// the dancers toward kick onsets without jumping or moving time backwards.
#[derive(Clone, Copy, Default)]
pub(super) struct Groove {
    motion: f32,
    repeat_reach: bool,
    floor: cast::Floor,
    tempo: f32,
    double_tempo: bool,
    correction: f32,
    previous: f32,
    elapsed: f32,
    since_hit: f32,
    kick_peak: f32,
    accent: f32,
    locked: bool,
    bass: f32,
    envelope: f32,
    hit: f32,
}

impl Groove {
    pub(super) fn advance(&mut self, dt: f32, bpm: f32, pulse: f32, bass: [f32; 2]) {
        if dt <= 0. || bpm <= 0. {
            return;
        }
        // Low render rates must not slow the music clock. Integrate a
        // normal delayed frame in small steps, but skip a genuine stall.
        if dt > 0.083 && dt <= 0.2 {
            let slices = (dt / 0.083).ceil() as usize;
            for _ in 0..slices {
                self.advance(dt / slices as f32, bpm, pulse, bass);
            }
            return;
        }
        let dt = dt.min(0.083);
        // Fold double-time estimates before easing the cadence, so crossing
        // the threshold never halves the step rate in a single frame.
        self.double_tempo = bpm > 190. || (self.double_tempo && bpm > 172.);
        let division = if self.double_tempo { 2. } else { 1. };
        let cadence = bpm / division;
        if self.tempo == 0. {
            self.tempo = cadence;
        }
        self.tempo += (cadence - self.tempo) * (1. - (-dt / 0.7).exp());
        let step = dt * self.tempo * division / 60.;
        let low = (bass[0] + bass[1]) * 0.5;
        let onset = low > 0.20 && pulse > 0.35 && pulse - self.previous > 0.18;
        self.since_hit = if onset { 0. } else { self.since_hit + step };
        // A short kick can peak a few frames after its onset. Carry its
        // strength into the next step so sparse kicks still drive full poses.
        if onset {
            self.kick_peak = 0.;
        }
        if (self.locked || onset) && self.since_hit < 0.22 {
            self.kick_peak = self.kick_peak.max(ease((low - 0.13) / 0.39));
        }
        let carry = self.kick_peak * (1. - ease((self.since_hit - 0.75) / 0.45));
        let level = ease((low - 0.18) / 0.48).max(carry);
        // A sustained low note can outlast the drums. Leave room for
        // syncopation before settling down, and keep counting through it.
        let break_amount = if self.locked {
            ease((self.since_hit - 2.) / 2.)
        } else {
            0.
        };
        // Two smoothing stages ease both ends of a change of gait. A full
        // change reaches 90% in ~1.6 s rising and ~2 s falling. The short
        // kick accent below bypasses this transition.
        let target = level * (1. - 0.72 * break_amount);
        let tau = if target > self.envelope { 0.41 } else { 0.51 };
        let blend = 1. - (-dt / tau).exp();
        self.envelope += (target - self.envelope) * blend;
        self.bass += (self.envelope - self.bass) * blend;
        self.elapsed += step;
        let delta = self.correction * (1. - (-step * 4.).exp());
        let delta = delta.clamp(-step * 0.16, step * 0.16);
        self.correction -= delta;
        let beat = self.motion.floor();
        self.motion += (step + delta) / division;
        if self.motion.floor() > beat {
            self.floor.on_beat(self.bass);
            // Commit the entire series on the downbeat. A brief bass hit
            // halfway through a cue must never trigger one isolated reach.
            if self.motion.floor() % choreography::CUE == 0. {
                self.repeat_reach = self.bass >= 0.55;
            }
        }
        self.hit *= (-dt * 10.).exp();
        if onset {
            self.hit = self.hit.max(pulse * ease((low - 0.15) / 0.31));
            let phase = self.motion * division;
            let error = phase.round() - phase;
            // Do not chase double kicks and syncopated subdivisions.
            if !self.locked || self.elapsed > 2.5 || (self.elapsed > 0.64 && error.abs() < 0.28) {
                self.correction = error;
                self.elapsed = 0.;
                self.locked = true;
            }
        }
        self.accent += (self.hit - self.accent) * (1. - (-dt / 0.035).exp());
        self.previous = pulse;
    }
}

impl Build {
    fn broad(self) -> bool {
        matches!(self, Self::Athletic | Self::Sturdy)
    }
}

impl Dancer {
    fn draw(&self, canvas: &mut RenderContext, skin: &mut Skin, pose: steps::Pose, bass: f32) {
        let drive = 0.10 + 0.90 * bass;
        let hip = pose.hip;
        let chest = pose.chest;
        let head = pose.head;
        let outfit = self.person.outfit;
        let broad = self.person.build.broad();
        let (waist, hips, build) = match self.person.build {
            Build::Athletic => (8.2, 9.0, 1.09),
            Build::Lean => (6.1, 8.1, 0.89),
            Build::Curvy => (7.7, 11., 1.06),
            Build::Sturdy => (10.9, 10.6, 1.18),
            Build::Regular => (8.3, 9.4, 1.),
        };
        let width = pose.width(broad);
        skin.path.truncate(0);
        skin.scale = self.scale;
        for sign in [-1., 1.] {
            if self.legs {
                let (thigh, knee, ankle, foot) = pose.leg(sign);
                let leg = match outfit {
                    Outfit::Flares => [5.2, 4.9, 3.65, 4.6, 3.9],
                    Outfit::Cargo => [5.65, 5.85, 5.05, 4.75, 2.55],
                    Outfit::Tee => [5.4, 5.3, 4.1, 4.25, 2.4],
                    _ => [5.25, 4.7, 2.9, 3.55, 1.8],
                };
                skin.limb(thigh, knee, ankle, leg.map(|r| r * build));
                let shoe = |along, down| ankle + foot * along + vec2(0., down);
                skin.stroke(&[
                    (shoe(-2.4, 0.85), 0.),
                    (shoe(-1.6, 0.78), 1.85),
                    (shoe(0., 0.9), 2.13),
                    (shoe(4.5, 1.54), 1.4),
                    (shoe(6.6, 2.), 0.),
                ]);
            }
            let (shoulder, elbow, wrist, hand) = pose.arm(broad, sign);
            // The clavicle and deltoid are part of the torso silhouette.
            // Overlap the upper arm along its axis, even at full extension.
            let axis = (elbow - shoulder).normalized();
            skin.stroke(&[
                (chest, 4.2),
                (chest + (shoulder - chest) * 0.56, 3.9),
                (shoulder, 3.65),
                (shoulder + axis * 2.7, 3.43),
                (shoulder + axis * 5., 2.65),
            ]);
            let sleeve = match outfit {
                Outfit::Jacket => [4.1, 3.85, 3., 3.2, 2.3],
                Outfit::Hoodie => [4.6, 4.3, 3.75, 3.8, 2.2],
                Outfit::Tee => [3.95, 4.05, 2.3, 2.4, 1.3],
                _ => [3.55, 3.05, 2.09, 2.34, 1.27],
            };
            skin.limb(shoulder, elbow, wrist, sleeve.map(|r| r * build));
            skin.hand(wrist, hand, sign, pose.pointing(sign), pose.open_hand(sign));
        }
        let spine = |t: f32| chest + (hip - chest) * t;
        let waist = match outfit {
            Outfit::Tee => waist + 1.2,
            Outfit::Jacket => waist + 0.9,
            Outfit::Hoodie => hips + 0.85,
            _ => waist,
        };
        skin.stroke(&[
            (spine(-0.14), 0.),
            (spine(-0.065), width * 0.69),
            (spine(0.035), width * 0.97),
            (spine(0.14), width * 0.97),
            (spine(0.32), width * 0.86),
            (spine(0.62), waist),
            (spine(0.93), hips),
            (spine(1.08), hips - 0.7),
            (spine(1.16), hips * 0.5),
            (spine(1.18), 0.),
        ]);
        if matches!(
            outfit,
            Outfit::Jacket | Outfit::Skirt | Outfit::Dress | Outfit::Tee | Outfit::Hoodie
        ) {
            let swing = (self.time * PI * 0.5 + self.seed - 0.7).sin() * drive;
            skin.hem(hip, hips, swing, outfit);
        }
        if outfit == Outfit::Hoodie {
            skin.stroke(&[
                (chest + vec2(-9.5, 1.), 0.),
                (chest + vec2(-5.4, -2.8), 3.4),
                (chest + vec2(0., -3.6), 4.2),
                (chest + vec2(5.4, -2.8), 3.4),
                (chest + vec2(9.5, 1.), 0.),
            ]);
        }
        skin.stroke(&[
            (chest + vec2(0., 4.), 5.6),
            (chest, 5.1),
            (chest + (head - chest) * 0.39, 3.0),
            (head, 3.45),
        ]);
        skin.head(&pose, self.seed, self.time, self.person.hair, drive);

        // A single backlit contour for the entire silhouette. All skin and
        // clothing occlude the light at overlaps, including hair and fingers.
        let light = vec2(self.side * 0.62, -0.46) * self.scale.clamp(1.0, 5.0);
        for (origin, color) in [(self.base + light, self.rim), (self.base, self.shadow)] {
            canvas.set_transform(Affine::translate((origin.x as f64, origin.y as f64)));
            canvas.set_paint(AlphaColor::from_rgb8(color.r(), color.g(), color.b()));
            canvas.fill_path(&skin.path);
        }
    }
}

// Reuse outline buffers for the entire crowd.
#[derive(Default)]
struct Skin {
    // The HTML gallery interpolates corresponding vertices between frames.
    #[cfg(test)]
    fixed_contours: bool,
    path: BezPath,
    right: Vec<(f64, f64)>,
    scale: f32,
}

impl Skin {
    // A continuous lower edge can swing independently of the spine without
    // folding the wide hem back on itself when the dancer leans sideways.
    fn hem(&mut self, hip: Vec2, hips: f32, swing: f32, outfit: Outfit) {
        let (length, flare) = match outfit {
            Outfit::Skirt => (14., 5.4),
            Outfit::Dress => (21., 6.6),
            Outfit::Jacket => (8., 2.2),
            Outfit::Hoodie => (6., 0.3),
            _ => (4., 1.),
        };
        let point = |x: f32, y: f32| {
            let p = (hip + vec2(x, y)) * self.scale;
            (p.x as f64, p.y as f64)
        };
        let offset = length * 0.2 * swing;
        let edge = |side: f32| point(offset + side * (hips + flare), length - side * offset * 0.5);
        self.path.move_to(point(-hips, -2.));
        self.path
            .quad_to(point(-hips - flare * 0.25, length * 0.55), edge(-1.));
        self.path.quad_to(point(offset, length + 1.7), edge(1.));
        self.path
            .quad_to(point(hips + flare * 0.25, length * 0.55), point(hips, -2.));
        self.path.close_path();
    }

    // Smooth both the spine and the muscle profile with the same cubic spline.
    // The local tangent gives the edge normal throughout the bend.
    fn stroke(&mut self, knots: &[(Vec2, f32)]) {
        self.right.clear();
        let steps = if self.scale > 3. { 4 } else { 2 };
        for i in 0..knots.len() - 1 {
            let (a, ra) = knots[i.saturating_sub(1)];
            let (b, rb) = knots[i];
            let (c, rc) = knots[i + 1];
            let (d, rd) = knots[(i + 2).min(knots.len() - 1)];
            let m = (c - a) * 0.5;
            let n = (d - b) * 0.5;
            let k = (c - b) * 3. - m * 2. - n;
            let l = (b - c) * 2. + m + n;
            for j in usize::from(i > 0)..=steps {
                let t = j as f32 / steps as f32;
                let p = b + (m + (k + l * t) * t) * t;
                let normal = (m + (2. * k + 3. * l * t) * t).normalized().rot90();
                let radius = rb
                    + (rc - rb) * (3. - 2. * t) * t * t
                    + 0.5 * t * (1. - t) * ((rc - ra) * (1. - t) - (rd - rb) * t);
                // Give every closed contour the same winding. A non-zero
                // fill merges intersecting shoulders, fingers, hair and limbs.
                let edge = |sign: f32| {
                    let v = (p + normal * (sign * radius.max(0.))) * self.scale;
                    (v.x as f64, v.y as f64)
                };
                if self.right.is_empty() {
                    self.path.move_to(edge(-1.));
                } else {
                    self.path.line_to(edge(-1.));
                }
                self.right.push(edge(1.));
            }
        }
        for &p in self.right.iter().rev() {
            self.path.line_to(p);
        }
        self.path.close_path();
    }

    fn limb(
        &mut self,
        start: Vec2,
        joint: Vec2,
        end: Vec2,
        [root, bulge, hinge, muscle, tip]: [f32; 5],
    ) {
        let upper = joint - start;
        let lower = end - joint;
        let a = upper.normalized();
        let b = lower.normalized();
        // A tight fold viewed head-on can reverse the spline tangent
        // and punch a hole through the elbow. Overlap two rounded ends.
        let split = a.dot(b) < -0.5 || lower.length() < 5. || upper.length() < 5.;
        #[cfg(test)]
        let split = split || self.fixed_contours;
        if split {
            self.stroke(&[
                (start - a * root, 0.),
                (start, root),
                (start + upper * 0.4, bulge),
                (joint, hinge),
                (joint + a * hinge, 0.),
            ]);
            self.stroke(&[
                (joint - b * hinge, 0.),
                (joint, hinge),
                (joint + lower * 0.35, muscle),
                (end, tip),
                (end + b * tip, 0.),
            ]);
            return;
        }
        self.stroke(&[
            (start - a * root, 0.),
            (start - a * root * 0.65, root * 0.76),
            (start, root),
            (start + upper * 0.38, bulge),
            (joint - upper * 0.24, hinge * 1.14),
            (joint + (b - a) * 0.49, hinge),
            (joint + lower * 0.23, muscle),
            (joint + lower * 0.46, muscle * 0.92),
            (end - lower * 0.09, tip),
            (end, tip),
            (end + b * tip.min(2.4), 0.),
        ]);
    }

    fn hand(&mut self, wrist: Vec2, forward: Vec2, sign: f32, point: f32, open: f32) {
        let across = forward.rot90() * sign;
        let knuckle = wrist + forward * 4.;
        self.stroke(&[
            (wrist - forward * 0.6, 1.26),
            (wrist + forward * 1.3, 1.63),
            (knuckle - forward * 0.8, 1.93),
            (knuckle, 1.75),
            (knuckle + forward * 1.2, 0.),
        ]);
        self.stroke(&[
            (wrist + forward, 0.77),
            (wrist + forward * 2.55 + across * 1.66, 0.86),
            (knuckle + across * 2.55, 0.48),
            (knuckle + across * 2.84 + forward * 0.5, 0.),
        ]);
        for i in 0..4 {
            let offset = 1.5 - i as f32;
            let p = knuckle + across * offset * 0.9;
            let extended = [3.37, 3.72, 3.29, 2.51][i];
            let length = egui::lerp(1.12..=extended, open);
            let length = egui::lerp(length..=if i == 0 { 4.3 } else { 0.8 }, point);
            let v = (forward + across * offset * (0.15 + 0.13 * open - 0.1 * point)) * length;
            self.stroke(&[
                (p - forward * 0.66, 0.55),
                (p + v * 0.44, 0.48),
                (p + v * 0.91, 0.37),
                (p + v, 0.),
            ]);
        }
    }

    fn head(&mut self, pose: &steps::Pose, seed: f32, beat: f32, style: Hair, drive: f32) {
        use Hair::*;
        let tilt = (pose.head.x - pose.chest.x) * 0.046 - 0.032 * pose.tilt;
        let right = Vec2::angled(tilt);
        let p = |x, y| pose.head + right * x - right.rot90() * y;
        self.stroke(&[
            (p(0., -7.5), 0.),
            (p(0., -6.92), 3.12),
            (p(0., -5.), 5.13),
            (p(0., -2.), 5.78),
            (p(0., 1.3), 5.24),
            (p(0., 4.5), 4.1),
            (p(0., 6.), 2.3),
            (p(0., 6.4), 0.),
        ]);
        let side = seed.cos().signum();
        let wind =
            drive * (2.5 * (beat * PI - 1.15).sin() * side + 1.5 * (beat * PI * 0.5 + seed).cos());
        // The roots follow the head. Longer ends hang under gravity and
        // trail the weight transfer instead of rotating like a rigid helmet.
        let strand = |x: f32, y: f32| {
            let drag = (y / 17.).clamp(0., 1.);
            pose.head + vec2(x + drag * (wind - pose.hip.x * 0.18), y)
        };
        // A cheek and the bridge of the nose emerge as the head turns.
        let x = pose.look * 5.6;
        self.stroke(&[
            (p(0.79 * x, -2.8), 1.2),
            (p(x, 0.2), 1.28),
            (p(1.09 * x, 1.), 1.12),
            (p(0.93 * x, 1.52), 0.79),
            (p(0.79 * x, 3.8), 0.42),
        ]);
        match style {
            Bun => self.stroke(&[
                (p(-side * 2., -10.9), 0.),
                (p(-side * 2., -10.), 2.4),
                (p(-side * 2., -7.), 3.8),
                (p(-side * 2., -5.), 3.),
                (p(-side * 2., -3.), 0.),
            ]),
            Bob | Long => {
                let length = if style == Bob { 8.5 } else { 22. };
                for i in -2..=2 {
                    let x = i as f32;
                    let tip = strand(x * 3.1, length + 1.4 * (x + seed).cos());
                    self.stroke(&[
                        (p(x * 1.52, -4.5), 1.8),
                        (p(x * 2., 0.), 2.14),
                        (strand(x * 2.32, length * 0.4), 2.4),
                        (tip - vec2(x * 0.32, length * 0.23), 1.91),
                        (tip, 0.),
                    ]);
                }
            }
            Ponytail => {
                let back = -0.75 * pose.look - 0.25 * side;
                self.stroke(&[
                    (p(back * 3., -5.), 2.6),
                    (p(back * 6.2, -4.5), 3.),
                    (strand(back * 8.4, 1.5), 2.64),
                    (strand(back * 10.1, 10.), 2.1),
                    (strand(back * 12.7 + wind, 14.), 0.),
                ]);
            }
            Curls => {
                for i in 0..13 {
                    let angle = i as f32 * TAU / 13.;
                    let center =
                        p(0., -2.6) + Vec2::angled(angle) * (4.7 + 0.38 * (angle * 5.).cos());
                    let at = |y| center + vec2(0., y);
                    self.stroke(&[
                        (at(-2.8), 0.),
                        (at(-1.6), 2.29),
                        (center, 2.8),
                        (at(1.6), 2.29),
                        (at(2.8), 0.),
                    ]);
                }
            }
            Cap => {
                self.stroke(&[
                    (p(0., -8.6), 0.),
                    (p(0., -7.7), 3.4),
                    (p(0., -5.), 6.25),
                    (p(0., -2.), 6.4),
                    (p(0., -0.5), 4.4),
                ]);
                let brim = 6. + 3. * pose.look.abs();
                let offset = 3. * pose.look;
                self.stroke(&[
                    (p(offset - brim, -2.), 0.),
                    (p(offset - 0.75 * brim, -2.35), 0.87),
                    (p(offset, -2.8), 1.13),
                    (p(offset + 0.75 * brim, -2.35), 0.87),
                    (p(offset + brim, -2.), 0.),
                ]);
            }
            SideSweep => self.stroke(&[
                (p(-3.9 * side, -5.2), 0.),
                (p(-0.4 * side, -6.1), 2.45),
                (p(3.8 * side, -4.6), 3.1),
                (p(5.1 * side, -0.5), 3.45),
                (strand(5.6 * side, 4.), 3.3),
                (strand(7.7 * side, 9.5), 2.75),
                (strand(10.2 * side, 13.), 1.65),
                (strand(10.5 * side, 16.), 0.),
            ]),
            Fade => self.stroke(&[
                (p(-5.4 * side, -2.), 0.),
                (p(-4.1 * side, -5.3), 1.82),
                (p(-1.6 * side, -7.1), 2.45),
                (p(1.7 * side, -7.5), 2.7),
                (p(4.1 * side, -5.7), 2.1),
                (p(5.3 * side, -2.4), 0.),
            ]),
            Waves => {
                for sign in [-1., 1.] {
                    self.stroke(&[
                        (p(0., -6.5), 1.75),
                        (p(3.9 * sign, -4.7), 3.5),
                        (p(5.5 * sign, -0.5), 2.65),
                        (strand(6.6 * sign, 3.4), 3.35),
                        (strand(6.3 * sign, 7.6), 2.9),
                        (strand(8.7 * sign, 10.8), 2.35),
                        (strand(6.5 * sign, 13.5), 0.),
                    ]);
                }
            }
            Quiff => self.stroke(&[
                (p(-5.3 * side, -3.5), 0.),
                (p(-3.3 * side, -5.9), 2.1),
                (p(1.7 * side, -7.5), 3.4),
                (p(5.6 * side, -8.4), 2.3),
                (p(7.5 * side, -10.8), 0.),
            ]),
            Braids => {
                for sign in [-1., 1.] {
                    let end = strand(sign * 7.4, 19.);
                    self.stroke(&[
                        (p(2.4 * sign, -6.3), 2.1),
                        (p(5.3 * sign, -2.5), 2.45),
                        (strand(sign * 5.7, 2.6), 1.75),
                        (end - vec2(sign * 0.8, 2.3), 1.18),
                        (end, 0.),
                    ]);
                }
            }
            Twists => {
                for i in -3..=3 {
                    let u = i as f32 / 3.;
                    let len = 10.4 - 3.5 * u.abs() + 2.1 * side * u + 1.6 * (seed + 8.1 * u).sin();
                    let end = strand(9.4 * u + 0.6 * side, len);
                    self.stroke(&[
                        (p(3.4 * u, -6.5 + 1.5 * u.abs()), 2.15),
                        (p(5.35 * u, -2.5), 2.55),
                        (strand(7.5 * u, 1.4), 1.91),
                        (end - vec2(u, 2.2), 1.32),
                        (end, 0.),
                    ]);
                }
            }
            Crop => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roster::ROSTER;

    const STYLES: [Steps; 5] = [
        Steps::Club,
        Steps::Festival,
        Steps::Disco,
        Steps::Rock,
        Steps::Sway,
    ];

    #[test]
    fn crowd_uses_physical_pixels_up_to_uhd_and_respects_gpu_limits() {
        let rect = egui::Rect::from_min_size(Pos2::ZERO, vec2(1920., 734.4));
        assert_eq!(crowd_size(rect, 2., 8192), [3840, 1469]);
        assert_eq!(crowd_size(rect, 1., 8192), [1920, 734]);
        assert_eq!(crowd_size(rect, 2., 2048), [2048, 783]);
    }

    #[test]
    fn steps_lock_to_offset_kicks_without_jumps_or_following_double_hits() {
        let mut groove = Groove::default();
        let step = 1. / 60.;
        let mut last = 0.;
        for i in 1..360 {
            let pulse = f32::from(matches!(i % 60, 22 | 32));
            groove.advance(step / 2., 120., pulse, [0.65; 2]);
            let time = groove.motion;
            assert!((0.71 * step..1.29 * step).contains(&(time - last)));
            if i > 180 && i % 60 == 22 {
                assert!((time - time.round()).abs() < 0.01);
                assert!(groove.hit == 1. && groove.accent > 0.);
            }
            last = time;
        }
        let frozen = (groove.motion, groove.accent);
        groove.advance(0., 120., 1., [0.; 2]);
        assert_eq!((groove.motion, groove.accent), frozen);
    }

    pub(super) fn dancer(steps: Steps) -> Dancer {
        Dancer {
            base: Pos2::ZERO,
            scale: 1.,
            person: &ROSTER[0],
            cue: 0,
            repeat_reach: true,
            seed: ROSTER[0].seed(),
            shadow: Color32::BLACK,
            rim: Color32::WHITE,
            side: 1.,
            time: 0.,
            legs: true,
            steps,
            pair: None,
        }
    }

    #[test]
    fn late_tempo_detection_never_rewinds_the_dance() {
        for fps in [8, 24, 60] {
            let mut groove = Groove::default();
            let mut previous = 0.;
            for bpm in [110., 164., 120.] {
                for _ in 0..6 * fps {
                    groove.advance(1. / fps as f32, bpm, 0., [0.; 2]);
                    let now = groove.motion;
                    assert!(now > previous && now - previous < 3. / fps as f32);
                    previous = now;
                }
                assert!((groove.tempo - bpm).abs() < 0.1);
            }
        }
    }

    #[test]
    fn reaches_start_and_stop_only_on_a_cue_boundary() {
        let mut groove = Groove::default();
        for i in 1..=34 * 30 {
            let level = if (120..540).contains(&i) { 1. } else { 0. };
            groove.advance(1. / 60., 120., 0., [level; 2]);
            assert_eq!(groove.repeat_reach, (16.0..32.0).contains(&groove.motion));
        }
    }

    #[test]
    fn bass_changes_the_motion_even_at_constant_tempo() {
        let mut groove = Groove::default();
        for _ in 1..=120 {
            groove.advance(1. / 60., 120., 0., [0.85; 2]);
        }
        let dancer = dancer(Steps::Club);
        let strong = dancer.pose(groove.bass, 1.);
        let held = groove.bass;
        groove.advance(0.05, 120., 0., [0.; 2]);
        assert!(groove.bass > 0.9 * held);
        for _ in 124..=360 {
            groove.advance(1. / 60., 120., 0., [0.12; 2]);
        }
        let quiet = dancer.pose(groove.bass, 1.);
        assert!((strong.hip - quiet.hip).length() > 2.);
        assert!(groove.bass < 0.01);
    }

    #[test]
    fn dancers_slow_down_in_a_break_and_recover_on_the_same_clock() {
        let mut groove = Groove::default();
        let mut d = dancer(Steps::Disco);
        let mut history = [Arm::default(); 2];
        let mut last = d.pose(0., 0.);
        let mut travel = [0.; 3];
        let dt = 60. / 128. / 30.;
        for (section, distance) in travel.iter_mut().enumerate() {
            for frame in 0..240 {
                let pulse = (-4.8 * (frame % 30) as f32 / 30.).exp();
                let bass = if section == 1 {
                    0.13
                } else {
                    0.46 + 0.4 * pulse
                };
                // Leave the same pulse and tempo in the quiet section.
                groove.advance(dt, 128., pulse, [bass; 2]);
                d.time = groove.motion;
                let mut pose = d.pose(groove.bass, groove.accent);
                pose.limit_arms(Some(dt), &mut history);
                if frame >= 120 {
                    *distance += (pose.hip - last.hip).length();
                    for side in [-1., 1.] {
                        *distance += (pose.arm(false, side).2 - last.arm(false, side).2).length();
                    }
                }
                last = pose;
            }
        }
        let [before, quiet, after] = travel;
        assert!(quiet > 0. && before.min(after) > 3. * quiet, "{travel:?}");
        assert!((groove.motion - 24.).abs() < 0.05);
    }

    #[test]
    fn a_sustained_bass_note_does_not_replace_missing_kicks() {
        let mut groove = Groove::default();
        for beat in 0..19 {
            for frame in 0..30 {
                let pulse = f32::from(frame == 0 && !(5..14).contains(&beat));
                groove.advance(60. / 128. / 30., 128., pulse, [0.8; 2]);
            }
            match beat {
                4 | 5 | 18 => assert!(groove.bass > 0.85),
                13 => assert!(groove.bass < 0.35),
                _ => {}
            }
        }
    }

    #[test]
    fn slow_redraws_keep_up_with_playback() {
        for fps in [8, 10, 12, 20, 30, 60] {
            let mut groove = Groove::default();
            for _ in 0..fps * 8 {
                groove.advance(1. / fps as f32, 120., 0., [0.55; 2]);
            }
            assert!((groove.motion - 16.).abs() < 0.001, "{fps} fps");
        }
    }

    #[test]
    fn club_tempos_keep_each_beat_and_fold_only_double_time() {
        for (bpm, rate) in [
            (84., 1.4),
            (120., 2.),
            (128., 128. / 60.),
            (150., 2.5),
            (180., 3.),
            (240., 2.),
        ] {
            let mut groove = Groove::default();
            for frame in 0..180 {
                let last = groove.bass;
                let level = if frame < 90 { 1. } else { 0. };
                groove.advance(1. / 60., bpm, 0., [level; 2]);
                assert!((groove.bass - last).abs() <= 1. / 60. + 0.00001);
            }
            assert!((groove.motion - 3. * rate).abs() < 0.001);
            let before = groove.motion;
            groove.advance(0.45, bpm, 1., [1.; 2]);
            assert!(groove.motion - before <= rate * 0.084);
        }
    }

    #[test]
    fn backbeats_keep_the_song_tempo() {
        use super::super::{Lights, Show};
        for bpm in [120., 150., 164.] {
            let mut show = Show::default();
            show.style.bpm = bpm;
            for frame in 0..=600 {
                show.advance(
                    1,
                    frame as f64 / 60.,
                    [0.5; 2],
                    Lights {
                        kick_bpm: Some(bpm / 2.),
                        ..Default::default()
                    },
                );
            }
            assert!((show.groove.motion - bpm / 6.).abs() < 0.01);
        }
    }

    #[test]
    fn short_kicks_drive_the_steps_even_with_faster_treble_and_metadata() {
        use super::super::{Lights, Show};
        let mut show = Show::default();
        show.style.bpm = 160.;
        let mut previous = 0.;
        for frame in 0..480 {
            let kick = frame % 30 == 0;
            let high = f32::from(frame % 10 == 5);
            let lights = Lights {
                pulse: f32::from(kick),
                bass: [if kick { 0.68 } else { 0.05 }; 2],
                sparkle: high,
                treble: [high; 2],
                kick_bpm: (frame >= 90).then_some(120.),
                ..Default::default()
            };
            show.advance(1, frame as f64 / 60., [high; 2], lights);
            let groove = show.groove;
            if frame >= 360 {
                assert!(groove.bass > 0.82, "frame {frame}, bass {}", groove.bass);
                if kick {
                    assert!((groove.motion - groove.motion.round()).abs() < 0.02);
                    assert!((groove.motion - previous - 1.).abs() < 0.02);
                }
                if frame % 30 == 2 {
                    assert!(groove.accent > 0.5);
                }
                if frame % 30 == 15 {
                    assert!(groove.accent < 0.15);
                }
            }
            if kick {
                previous = groove.motion;
            }
        }
    }

    #[test]
    fn weak_transients_cannot_reset_the_beat_or_trigger_a_dip() {
        let mut groove = Groove::default();
        for frame in 0..180 {
            let pulse = f32::from(frame % 8 == 3);
            groove.advance(1. / 60., 120., pulse, [0.13; 2]);
        }
        assert!(!groove.locked);
        assert_eq!((groove.bass, groove.accent), (0., 0.));
        assert!((groove.motion - 6.).abs() < 0.001);
    }

    #[test]
    fn changes_of_pace_take_one_to_three_seconds_but_accents_are_immediate() {
        for fps in [24, 30, 60, 120] {
            let dt = 1. / fps as f32;
            let mut groove = Groove::default();
            groove.advance(dt, 90., 0., [0.; 2]);
            for loud in [true, false] {
                let (from, to) = if loud { (90., 150.) } else { (150., 90.) };
                for frame in 0..3 * fps {
                    let pulse = f32::from(loud && (frame * 5) % (2 * fps) < 5);
                    groove.advance(dt, to, pulse, [f32::from(loud); 2]);
                    if loud && frame == 0 {
                        assert!(groove.accent > 0.1 && groove.bass < 0.02);
                    }
                    let pace = (groove.tempo - from) / (to - from);
                    let energy = if loud { groove.bass } else { 1. - groove.bass };
                    if frame + 1 == fps {
                        assert!((0.2..0.85).contains(&energy), "{fps} fps, {energy}");
                        assert!((0.5..0.85).contains(&pace));
                    }
                    if frame + 1 == 3 * fps {
                        assert!(energy > 0.94 && pace > 0.95, "{fps} fps, {energy} {pace}");
                    }
                }
            }
        }
    }

    #[test]
    fn arms_remain_connected_to_the_rib_cage_at_every_angle() {
        for style in STYLES {
            let mut d = dancer(style);
            for frame in 0..64 * 12 {
                d.time = frame as f32 / 12.;
                for broad in [false, true] {
                    let pose = d.pose(1., 0.);
                    let down = (pose.hip - pose.chest).normalized();
                    for side in [-1., 1.] {
                        let (socket, elbow, _, _) = pose.arm(broad, side);
                        let outward = down.rot90() * side;
                        let offset = socket - pose.chest;
                        assert!((0.6..0.8).contains(&(offset.dot(outward) / pose.width(broad))));
                        assert!((-0.6..3.5).contains(&offset.dot(down)));
                        assert!((elbow - socket).dot(outward) > 1.);
                    }
                }
            }
        }
    }

    #[test]
    fn shoulder_contours_are_filled_from_chest_to_elbow() {
        let mut d = dancer(Steps::Disco);
        d.base = egui::pos2(150., 272.);
        d.scale = 2.;
        let mut skin = Skin::default();
        let groove = Groove {
            bass: 1.,
            ..Default::default()
        };
        let mut canvas = RenderContext::new(300, 280);
        let mut image = egui::ColorImage::filled([300, 280], Color32::TRANSPARENT);
        for person in &ROSTER {
            d.person = person;
            d.seed = person.seed();
            for i in 0..128 {
                d.time = i as f32 * 0.5;
                let pose = d.pose(1., 0.);
                canvas.reset();
                d.draw(&mut canvas, &mut skin, pose, groove.bass);
                canvas.flush();
                canvas.render_to_buffer(image.as_raw_mut(), 300, 280, RenderMode::OptimizeSpeed);
                for side in [-1., 1.] {
                    let (socket, elbow, _, _) = pose.arm(person.build.broad(), side);
                    for (from, to) in [(pose.chest, socket), (socket, elbow)] {
                        for sample in 0..=32 {
                            let p = d.base + egui::lerp(from..=to, sample as f32 / 32.) * d.scale;
                            assert!(
                                image[(p.x as usize, p.y as usize)].a() > 240,
                                "gap for {} at {:?} on count {}",
                                person.name,
                                p,
                                d.time
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn planted_shoes_do_not_slide_through_a_bass_drop_or_a_change_of_step() {
        for style in STYLES {
            let mut d = dancer(style);
            let mut groove = Groove::default();
            let mut reference = d.pose(0., 0.);
            for frame in 0..3600 {
                let level = if frame % 180 < 120 { 0.92 } else { 0.06 };
                groove.advance(1. / 60., 128., 0., [level; 2]);
                d.time = groove.motion;
                let pose = d.pose(groove.bass, 0.);
                for side in [-1., 1.] {
                    let (_, _, ankle, shoe) = pose.leg(side);
                    let planted = reference.leg(side).2;
                    if ankle.y >= -3.1001 && planted.y >= -3.1001 {
                        assert!(
                            (ankle.x - planted.x).abs() < 0.05,
                            "{style:?}, {frame}, {ankle:?} {planted:?}"
                        );
                        assert!(shoe.y.abs() < 0.001);
                    }
                }
                reference = pose;
            }
        }
    }

    #[test]
    fn neighbours_keep_distinct_gestures_even_during_a_break() {
        let cast = Cast::default();
        for bass in [0., 0.4, 1.] {
            let mut gestures = std::collections::HashSet::new();
            for index in 0..COUNT {
                let mut d = dancer(Steps::Club);
                d.person = cast.person(index);
                d.seed = d.person.seed();
                d.cue = cast.cue(index);
                // Compare both hands relative to the waist over four beats.
                // Ignore small differences in height and timing.
                let gesture: [_; 4] = std::array::from_fn(|i| {
                    d.time = i as f32 + 0.5;
                    let pose = d.pose(bass, 0.);
                    [-1., 1.].map(|s| ((pose.arm(false, s).2.y - pose.hip.y) / 8.).round() as i8)
                });
                gestures.insert(gesture);
            }
            let minimum = if bass == 0. { 4 } else { 8 };
            assert!(gestures.len() >= minimum, "bass {bass}, {gestures:?}");
        }
    }

    #[test]
    fn phrases_preserve_support_and_joint_continuity() {
        for style in STYLES {
            for (id, person) in ROSTER.iter().enumerate() {
                let mut d = dancer(style);
                d.person = person;
                d.seed = person.seed();
                d.cue = id % COUNT;
                let mut last = d.pose(1., 0.);
                for i in 1..=192 * 40 {
                    d.time = i as f32 / 40.;
                    let pose = d.pose(1., 0.);
                    let [left, right] = [-1., 1.].map(|s| pose.leg(s).2);
                    assert!((left.y.max(right.y) + 3.1).abs() < 0.001);
                    assert!(
                        (pose.head - last.head).length() < 3.,
                        "{style:?}, {id}, {}",
                        d.time
                    );
                    for side in [-1., 1.] {
                        let (shoulder, elbow, wrist, _) = pose.arm(false, side);
                        // A segment pointing into the scene is foreshortened.
                        assert!((elbow - shoulder).length() <= 16.201);
                        assert!((0.0..14.41).contains(&(wrist - elbow).length()));
                        let old = last.arm(false, side).2;
                        let speed = (old - wrist).length() * 40.;
                        assert!(speed < 150., "{style:?}, {id}, {}, speed {speed}", d.time);
                    }
                    last = pose;
                }
            }
        }
    }
}
