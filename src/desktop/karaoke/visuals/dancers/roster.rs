//! The people on the floor. A person's silhouette, timing and favourite
//! steps stay together, even when they return in a different row or genre.
use super::steps::Move;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hair {
    Bun,
    Bob,
    Ponytail,
    Curls,
    Long,
    Crop,
    Cap,
    SideSweep,
    Quiff,
    Braids,
    Fade,
    Twists,
    Waves,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Outfit {
    Tee,
    Fitted,
    Jacket,
    Skirt,
    Flares,
    Hoodie,
    Dress,
    Cargo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Build {
    Lean,
    Athletic,
    Curvy,
    Sturdy,
    Regular,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Rhythm {
    Smooth,
    Bouncy,
    Grounded,
    Crisp,
    Relaxed,
}

pub(super) struct Person {
    pub name: &'static str,
    pub hair: Hair,
    pub outfit: Outfit,
    pub build: Build,
    pub height: u8,
    pub rhythm: Rhythm,
    pub steps: [Move; 3],
    pub accent: Move,
}

impl Person {
    // Keep fine variations such as parting, handedness and wrist delay
    // independent of the order of the roster and the draw for this track.
    pub fn seed(&self) -> f32 {
        let phase = eframe::egui::Id::new(self.name).value() as u16;
        std::f32::consts::TAU * f32::from(phase) / 65536.
    }
}

const fn person(
    name: &'static str,
    look: (Hair, Outfit, Build),
    height: u8,
    rhythm: Rhythm,
    steps: [Move; 3],
    accent: Move,
) -> Person {
    let (hair, outfit, build) = look;
    Person {
        name,
        hair,
        outfit,
        build,
        height,
        rhythm,
        steps,
        accent,
    }
}

use Build::*;
use Hair::*;
use Move::*;
use Outfit::*;
use Rhythm::*;

// The first step is the one they keep coming back to. Save their big
// gesture for a musical accent so the whole floor doesn't reach up at once.
#[rustfmt::skip]
pub(super) static ROSTER: [Person; 50] = [
    person("Maya",   (SideSweep, Flares, Lean),     103, Smooth,   [Skate, SideRock, CrossStep],     Wave),
    person("Malik",  (Fade, Hoodie, Athletic),     106, Grounded, [Shoulder, HeelTap, TwoStep],     Pump),
    person("Lina",   (Bob, Skirt, Curvy),           94, Bouncy,   [DoubleTap, StepTouch, Shimmy],    Point),
    person("Hugo",   (Curls, Tee, Sturdy),          98, Relaxed,  [HeelTap, TwoStep, Shoulder],      Clap),
    person("Sacha",  (Cap, Cargo, Lean),           101, Crisp,    [Flick, DoubleTap, CrossStep],     Jack),
    person("Inès",   (Braids, Fitted, Athletic),   100, Smooth,   [BodyRoll, Dip, SideRock],         Lift),
    person("Jules",  (Quiff, Jacket, Regular),     105, Crisp,    [CrossStep, HeelTap, Roll],        Point),
    person("Yuna",   (Ponytail, Dress, Lean),       93, Bouncy,   [StepTouch, Shimmy, TwoStep],      Open),
    person("Alma",   (Bun, Fitted, Curvy),         102, Smooth,   [SideRock, BodyRoll, StepTouch],   Wave),
    person("Eli",    (Twists, Jacket, Athletic),   104, Grounded, [TwoStep, Skate, Shoulder],        Jack),
    person("Oscar",  (Crop, Tee, Regular),          95, Relaxed,  [Shoulder, SideRock, Roll],        Open),
    person("Nora",   (Long, Flares, Curvy),        104, Bouncy,   [Shimmy, CrossStep, DoubleTap],    Point),
    person("Lucie",  (Waves, Dress, Regular),       96, Relaxed,  [StepTouch, SideRock, BodyRoll],   Lift),

    person("Romane", (SideSweep, Jacket, Athletic), 99, Crisp,    [Roll, Flick, HeelTap],            Clap),
    person("Idris",  (Fade, Fitted, Sturdy),       102, Bouncy,   [Dip, TwoStep, DoubleTap],         Pump),
    person("Kim",    (Bob, Cargo, Lean),            96, Grounded, [Skate, CrossStep, Dip],           Jack),
    person("Lou",    (Curls, Skirt, Regular),       92, Smooth,   [CrossStep, StepTouch, SideRock],  Lift),
    person("Noé",    (Cap, Tee, Sturdy),           101, Relaxed,  [TwoStep, Shoulder, HeelTap],      Wave),
    person("Awa",    (Braids, Dress, Curvy),       105, Bouncy,   [Flick, Shimmy, DoubleTap],        Open),
    person("Enzo",   (Quiff, Flares, Lean),        100, Smooth,   [BodyRoll, Skate, Roll],           Point),
    person("Ambre",  (Ponytail, Hoodie, Regular),   98, Crisp,    [HeelTap, Roll, Flick],            Pump),
    person("Camille",(Bun, Jacket, Lean),          106, Relaxed,  [DoubleTap, SideRock, StepTouch],  Clap),
    person("Isaac",  (Twists, Tee, Sturdy),         96, Grounded, [Dip, Shoulder, BodyRoll],         Lift),
    person("Alex",   (Crop, Cargo, Athletic),      108, Crisp,    [TwoStep, DoubleTap, Flick],       Jack),
    person("Lola",   (Long, Skirt, Lean),           95, Smooth,   [Roll, CrossStep, BodyRoll],       Open),
    person("Maël",   (Waves, Jacket, Regular),     103, Bouncy,   [SideRock, HeelTap, Shoulder],     Wave),

    person("Zoé",    (SideSweep, Skirt, Curvy),     96, Bouncy,   [Shimmy, DoubleTap, SideRock],     Clap),
    person("Nino",   (Fade, Cargo, Regular),        94, Crisp,    [DoubleTap, Skate, HeelTap],       Pump),
    person("Aya",    (Bob, Dress, Lean),           100, Smooth,   [StepTouch, CrossStep, Roll],      Lift),
    person("Sam",    (Curls, Hoodie, Athletic),    107, Grounded, [SideRock, TwoStep, Dip],          Open),
    person("Nina",   (Cap, Jacket, Curvy),          97, Relaxed,  [HeelTap, Skate, StepTouch],       Point),
    person("Joy",    (Braids, Flares, Lean),       103, Crisp,    [CrossStep, Shimmy, Flick],        Jack),
    person("Robin",  (Quiff, Tee, Sturdy),          99, Bouncy,   [Shoulder, TwoStep, Dip],          Clap),
    person("Cléo",   (Ponytail, Fitted, Athletic), 102, Grounded, [BodyRoll, Shoulder, Skate],       Wave),
    person("Léon",   (Bun, Hoodie, Sturdy),        105, Relaxed,  [Roll, HeelTap, TwoStep],          Pump),
    person("Zélie",  (Twists, Skirt, Curvy),        94, Smooth,   [Skate, BodyRoll, SideRock],       Open),
    person("Romy",   (Crop, Fitted, Lean),          97, Crisp,    [Shimmy, Flick, HeelTap],          Point),
    person("Tao",    (Long, Jacket, Regular),      107, Grounded, [Shoulder, Dip, CrossStep],        Jack),
    person("Rose",   (Waves, Flares, Curvy),       100, Relaxed,  [BodyRoll, StepTouch, Shimmy],     Lift),

    person("Mila",   (SideSweep, Dress, Regular),  101, Relaxed,  [SideRock, Roll, HeelTap],         Point),
    person("Axel",   (Fade, Tee, Lean),            104, Smooth,   [TwoStep, CrossStep, Skate],       Open),
    person("Louise", (Bob, Fitted, Athletic),       95, Crisp,    [Flick, StepTouch, DoubleTap],     Wave),
    person("Émile",  (Curls, Jacket, Regular),     101, Bouncy,   [HeelTap, Flick, Roll],            Jack),
    person("Ali",    (Cap, Hoodie, Athletic),      106, Grounded, [Roll, Dip, Shoulder],             Clap),
    person("Yara",   (Braids, Cargo, Regular),      98, Relaxed,  [CrossStep, Shoulder, DoubleTap],  Pump),
    person("Tom",    (Quiff, Fitted, Athletic),    100, Grounded, [Dip, BodyRoll, HeelTap],          Point),
    person("Léa",    (Ponytail, Skirt, Curvy),      93, Smooth,   [DoubleTap, Skate, StepTouch],     Lift),
    person("Iris",   (Bun, Dress, Regular),        104, Crisp,    [StepTouch, Roll, Shimmy],         Clap),
    person("Naël",   (Twists, Cargo, Lean),         99, Bouncy,   [Skate, TwoStep, Flick],           Pump),
    person("Max",    (Crop, Hoodie, Sturdy),       102, Grounded, [HeelTap, Dip, SideRock],          Wave),
];
