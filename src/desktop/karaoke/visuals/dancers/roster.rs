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
    person("Malik",  (Fade, Hoodie, Athletic),     106, Grounded, [Pull, ToeTouch, TwoStep],     Pump),
    person("Lina",   (Bob, Skirt, Curvy),           94, Bouncy,   [DoubleTap, StepTouch, Shimmy],    Point),
    person("Hugo",   (Curls, Tee, Sturdy),          98, Relaxed,  [ToeTouch, TwoStep, Pull],      Clap),
    person("Sacha",  (Cap, Cargo, Lean),           101, Crisp,    [Gather, DoubleTap, CrossStep],     Jack),
    person("Inès",   (Braids, Fitted, Athletic),   100, Smooth,   [HipSway, Bounce, SideRock],         Lift),
    person("Jules",  (Quiff, Jacket, Regular),     105, Crisp,    [CrossStep, ToeTouch, Roll],        Point),
    person("Yuna",   (Ponytail, Dress, Lean),       93, Bouncy,   [StepTouch, Shimmy, TwoStep],      Reach),
    person("Alma",   (Bun, Fitted, Curvy),         102, Smooth,   [SideRock, HipSway, StepTouch],   Wave),
    person("Eli",    (Twists, Jacket, Athletic),   104, Grounded, [TwoStep, Skate, Pull],        Jack),
    person("Oscar",  (Crop, Tee, Regular),          95, Relaxed,  [Pull, SideRock, Roll],        Reach),
    person("Nora",   (Long, Flares, Curvy),        104, Bouncy,   [Shimmy, CrossStep, DoubleTap],    Point),
    person("Lucie",  (Waves, Dress, Regular),       96, Relaxed,  [StepTouch, SideRock, HipSway],   Lift),

    person("Romane", (SideSweep, Jacket, Athletic), 99, Crisp,    [Roll, Gather, ToeTouch],            Clap),
    person("Idris",  (Fade, Fitted, Sturdy),       102, Bouncy,   [Bounce, TwoStep, DoubleTap],         Pump),
    person("Kim",    (Bob, Cargo, Lean),            96, Grounded, [Skate, CrossStep, Bounce],           Jack),
    person("Lou",    (Curls, Skirt, Regular),       92, Smooth,   [CrossStep, StepTouch, SideRock],  Lift),
    person("Noé",    (Cap, Tee, Sturdy),           101, Relaxed,  [TwoStep, Pull, ToeTouch],      Wave),
    person("Awa",    (Braids, Dress, Curvy),       105, Bouncy,   [Gather, Shimmy, DoubleTap],        Reach),
    person("Enzo",   (Quiff, Flares, Lean),        100, Smooth,   [HipSway, Skate, Roll],           Point),
    person("Ambre",  (Ponytail, Hoodie, Regular),   98, Crisp,    [ToeTouch, Roll, Gather],            Pump),
    person("Camille",(Bun, Jacket, Lean),          106, Relaxed,  [DoubleTap, SideRock, StepTouch],  Clap),
    person("Isaac",  (Twists, Tee, Sturdy),         96, Grounded, [Bounce, Pull, HipSway],         Lift),
    person("Alex",   (Crop, Cargo, Athletic),      108, Crisp,    [TwoStep, DoubleTap, Gather],       Jack),
    person("Lola",   (Long, Skirt, Lean),           95, Smooth,   [Roll, CrossStep, HipSway],       Reach),
    person("Maël",   (Waves, Jacket, Regular),     103, Bouncy,   [SideRock, ToeTouch, Pull],     Wave),

    person("Zoé",    (SideSweep, Skirt, Curvy),     96, Bouncy,   [Shimmy, DoubleTap, SideRock],     Clap),
    person("Nino",   (Fade, Cargo, Regular),        94, Crisp,    [DoubleTap, Skate, ToeTouch],       Pump),
    person("Aya",    (Bob, Dress, Lean),           100, Smooth,   [StepTouch, CrossStep, Roll],      Lift),
    person("Sam",    (Curls, Hoodie, Athletic),    107, Grounded, [SideRock, TwoStep, Bounce],          Reach),
    person("Nina",   (Cap, Jacket, Curvy),          97, Relaxed,  [ToeTouch, Skate, StepTouch],       Point),
    person("Joy",    (Braids, Flares, Lean),       103, Crisp,    [CrossStep, Shimmy, Gather],        Jack),
    person("Robin",  (Quiff, Tee, Sturdy),          99, Bouncy,   [Pull, TwoStep, Bounce],          Clap),
    person("Cléo",   (Ponytail, Fitted, Athletic), 102, Grounded, [HipSway, Pull, Skate],       Wave),
    person("Léon",   (Bun, Hoodie, Sturdy),        105, Relaxed,  [Roll, ToeTouch, TwoStep],          Pump),
    person("Zélie",  (Twists, Skirt, Curvy),        94, Smooth,   [Skate, HipSway, SideRock],       Reach),
    person("Romy",   (Crop, Fitted, Lean),          97, Crisp,    [Shimmy, Gather, ToeTouch],          Point),
    person("Tao",    (Long, Jacket, Regular),      107, Grounded, [Pull, Bounce, CrossStep],        Jack),
    person("Rose",   (Waves, Flares, Curvy),       100, Relaxed,  [HipSway, StepTouch, Shimmy],     Lift),

    person("Mila",   (SideSweep, Dress, Regular),  101, Relaxed,  [SideRock, Roll, ToeTouch],         Point),
    person("Axel",   (Fade, Tee, Lean),            104, Smooth,   [TwoStep, CrossStep, Skate],       Reach),
    person("Louise", (Bob, Fitted, Athletic),       95, Crisp,    [Gather, StepTouch, DoubleTap],     Wave),
    person("Émile",  (Curls, Jacket, Regular),     101, Bouncy,   [ToeTouch, Gather, Roll],            Jack),
    person("Ali",    (Cap, Hoodie, Athletic),      106, Grounded, [Roll, Bounce, Pull],             Clap),
    person("Yara",   (Braids, Cargo, Regular),      98, Relaxed,  [CrossStep, Pull, DoubleTap],  Pump),
    person("Tom",    (Quiff, Fitted, Athletic),    100, Grounded, [Bounce, HipSway, ToeTouch],          Point),
    person("Léa",    (Ponytail, Skirt, Curvy),      93, Smooth,   [DoubleTap, Skate, StepTouch],     Lift),
    person("Iris",   (Bun, Dress, Regular),        104, Crisp,    [StepTouch, Roll, Shimmy],         Clap),
    person("Naël",   (Twists, Cargo, Lean),         99, Bouncy,   [Skate, TwoStep, Gather],           Pump),
    person("Max",    (Crop, Hoodie, Sturdy),       102, Grounded, [ToeTouch, Bounce, SideRock],          Wave),
];
