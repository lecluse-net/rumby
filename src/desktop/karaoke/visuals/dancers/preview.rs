//! Generate a standalone review sheet with the actual silhouette contours.
//! cargo test --features desktop export_dancers -- --ignored
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Write;
use vello_cpu::kurbo::PathEl;

#[test]
#[ignore = "writes dist/poses.html"]
fn export_dancers() {
    std::fs::create_dir_all("dist").unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create("dist/poses.html").unwrap());
    let template =
        std::fs::read_to_string("src/desktop/karaoke/visuals/dancers/preview.html").unwrap();
    let template = template.replace("/*JOINTS*/", include_str!("references.json"));
    let (header, footer) = template.split_once("/*ROSTER*/").unwrap();
    write!(out, "{header}").unwrap();
    let mut canvas = RenderContext::new(1, 1);
    let mut skin = Skin {
        fixed_contours: true,
        ..Default::default()
    };
    use steps::Move::*;
    // Keep the cast and the leading foot fixed for direct comparisons.
    let cast = &roster::ROSTER[..3];
    let groups = [
        (
            "Pas",
            &[
                ClubStep, Shuffle, StepTouch, TwoStep, SideRock, Skate, CrossStep, DoubleTap,
                ToeTouch, Gather,
            ][..],
        ),
        ("Buste", &[Sway, Pull, Shimmy, Roll, HipSway, Bounce][..]),
        ("Accent", &[Point, Reach, Jack, Wave, Clap, Lift, Pump][..]),
    ];
    let routines = [
        Steps::Club,
        Steps::Festival,
        Steps::Disco,
        Steps::Rock,
        Steps::Sway,
    ]
    .into_iter()
    .map(|style| ("Suite", format!("Suite{style:?}"), style.routine(), None));
    let gestures = groups.into_iter().flat_map(|(group, moves)| {
        moves.iter().map(move |&step| {
            let (base, accent) = if group == "Accent" {
                (TwoStep, Some(step))
            } else {
                (step, None)
            };
            (group, format!("{step:?}"), [base; 4], accent)
        })
    });
    use steps::Performance;
    let captures = [
        Performance::Club,
        Performance::Shuffle,
        Performance::Stage,
        Performance::Cross,
    ]
    .into_iter()
    .map(|p| {
        (
            "Capture",
            format!("Track{p:?}"),
            [ClubStep; 4],
            None,
            Some(p),
        )
    });
    let others = routines
        .chain(gestures)
        .map(|(group, id, seq, accent)| (group, id, seq, accent, None));
    for (group, id, sequence, accent, capture) in captures.chain(others) {
        let names = sequence.map(|step| format!("{step:?}"));
        write!(
            out,
            "{{id:'{id}',group:'{group}',sequence:{names:?},clips:["
        )
        .unwrap();
        for person in cast {
            let mut d = tests::dancer(Steps::Club);
            d.person = person;
            d.seed = person.seed();
            let lead = 1.;
            let mut history = [Arm::default(); 2];
            let mut commands = String::new();
            let mut data = Vec::new();
            // Eight samples per beat at 120 BPM. Warm up the arm limiter
            // before recording, then interpolate matching vertices in HTML.
            let frames = if group == "Suite" || capture.is_some() {
                256
            } else if accent.is_some() {
                128
            } else {
                64
            };
            for i in -16..frames {
                d.time = i as f32 / 8.;
                let t = d.time;
                let kick = (-5. * d.time.rem_euclid(1.)).exp();
                let mut pose = if let Some(track) = capture {
                    track.pose(t, lead, d.seed, kick)
                } else {
                    d.phrase_pose(t, lead, kick, |_| sequence)
                };
                pose.carriage(person.rhythm, lead, d.time);
                if let Some(step) = accent {
                    pose.accent(step.pose(t, lead, d.seed, kick), d.accent());
                }
                pose.ground();
                pose.limit_arms(Some(1. / 16.), &mut history);
                if i < 0 {
                    continue;
                }
                canvas.reset();
                d.draw(&mut canvas, &mut skin, pose, 1.);
                let mut point = |p: vello_cpu::kurbo::Point| {
                    for v in [p.x, p.y] {
                        data.extend_from_slice(&((v * 128.).round() as i16).to_le_bytes());
                    }
                };
                let mut path = String::new();
                for el in skin.path.elements() {
                    path.push(match *el {
                        PathEl::MoveTo(p) => {
                            point(p);
                            'M'
                        }
                        PathEl::LineTo(p) => {
                            point(p);
                            'L'
                        }
                        PathEl::QuadTo(a, b) => {
                            point(a);
                            point(b);
                            'Q'
                        }
                        PathEl::ClosePath => 'Z',
                        PathEl::CurveTo(..) => unreachable!(),
                    });
                }
                if i == 0 {
                    commands = path;
                } else {
                    assert_eq!(commands, path);
                }
            }
            write!(
                out,
                "[{:?},{frames},'{commands}','{}'],",
                person.name,
                STANDARD.encode(data)
            )
            .unwrap();
        }
        writeln!(out, "]}},").unwrap();
    }
    write!(out, "{footer}").unwrap();
    out.flush().unwrap();
}

/// Export the live renderer with a deterministic kick track and a quiet bridge.
#[test]
#[ignore = "writes dist/karaoke-nouveaux-pas.mp4 with ffmpeg"]
fn export_crowd() {
    use super::super::{Lights, MusicTags, Stage, Style};
    let mut encoder = video("1280x490", "null", "dist/karaoke-nouveaux-pas.mp4");
    let mut input = encoder.stdin.take().unwrap();
    let mut stage = Stage {
        instrumental: 1.,
        ..Default::default()
    };
    stage.show.style = Style::for_track(
        &MusicTags {
            genre: "Electro".into(),
            ..Default::default()
        },
        Some(120.),
        Lights::default(),
    );
    let mut cache = Crowd::default();
    let bounds = egui::Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.));
    let mut rgb = vec![0u8; 1280 * 490 * 3];
    for frame in 0..960 {
        let bass = match frame {
            0..240 => 0.42,
            480..600 => 0.08,
            _ => 0.78,
        };
        let interval = if frame < 600 { 15 } else { 12 };
        let pulse = f32::from(frame % interval == 0 && bass > 0.1);
        stage.lights = Lights {
            pulse,
            bass: [0.05 + (bass - 0.05) * pulse; 2],
            kick_bpm: Some(1800. / interval as f32),
            drive: bass,
            ..Default::default()
        };
        stage.levels = [bass; 2];
        stage
            .show
            .advance(1, frame as f64 / 30., stage.levels, stage.lights);
        if frame == 0 {
            stage.show.cast = Cast::default();
        }
        let image = Club::new(&stage, bounds).render_crowd([1280, 490], &mut cache);
        for (y, row) in image.pixels.chunks_exact(1280).enumerate() {
            let glow = 1. - (y as f32 / 370. - 1.).abs();
            let bg = [49. + 194. * glow, 36. + 113. * glow, 105. + 62. * glow];
            for (dst, pixel) in rgb[y * 3840..].chunks_exact_mut(3).zip(row) {
                for c in 0..3 {
                    dst[c] = (pixel[c] as f32 + bg[c] * (1. - pixel.a() as f32 / 255.)) as u8;
                }
            }
        }
        input.write_all(&rgb).unwrap();
    }
    drop(input);
    assert!(encoder.wait().unwrap().success());
}

fn video(size: &str, filter: &str, path: &str) -> std::process::Child {
    use std::process::{Command, Stdio};
    std::fs::create_dir_all("dist").unwrap();
    Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            size,
            "-r",
            "30",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "17",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-vf",
            filter,
            path,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
#[ignore = "writes dist/six-pas.mp4 with ffmpeg"]
fn export_six_steps() {
    let names = [
        "Croisé balayé",
        "Fente diagonale",
        "Talons alternés",
        "Pointes croisées",
        "Course sur place",
        "Pas du patineur",
    ];
    let labels = names.iter().enumerate().map(|(i,name)|{
        format!("drawtext=font=Sans:text='0{}   {}':fontsize=24:fontcolor=0x202341:x={}-text_w/2:y={}",i+1,name,200+400*(i%3),368+410*(i/3))
    }).collect::<Vec<_>>().join(",");
    let mut encoder = video("1200x820", &labels, "dist/six-pas.mp4");
    let mut input = encoder.stdin.take().unwrap();
    let mut canvas = RenderContext::new(1200, 820);
    let mut skin = Skin::default();
    let mut history = [[Arm::default(); 2]; 6];
    let mut frame = egui::ColorImage::filled([1200, 820], Color32::TRANSPARENT);
    let mut rgb = vec![0u8; 1200 * 820 * 3];
    for f in 0..240 {
        canvas.reset();
        for (i, arms) in history.iter_mut().enumerate() {
            let mut d = tests::dancer(Steps::Club);
            d.person = &roster::ROSTER[i];
            d.seed = d.person.seed();
            d.scale = 3.12;
            d.base = egui::pos2((200 + 400 * (i % 3)) as f32, (347 + 410 * (i / 3)) as f32);
            d.shadow = Color32::from_rgb(25, 27, 51);
            d.rim = Color32::from_rgb(113, 81, 151);
            d.time = f as f32 / 15.;
            let mut pose = motion::showcase(i, d.time, d.person.rhythm);
            pose.limit_arms((f != 0).then_some(1. / 30.), arms);
            d.draw(&mut canvas, &mut skin, pose, 1.);
        }
        canvas.flush();
        canvas.render_to_buffer(frame.as_raw_mut(), 1200, 820, RenderMode::OptimizeSpeed);
        for (i, (dst, p)) in rgb.chunks_exact_mut(3).zip(&frame.pixels).enumerate() {
            let bg = [[226, 220, 248], [250, 223, 203], [197, 234, 228]]
                [(i % 1200 / 400 + i / 1200 / 410) % 3];
            for c in 0..3 {
                dst[c] = (p[c] as u16 + bg[c] * (255 - p.a() as u16) / 255) as u8;
            }
        }
        input.write_all(&rgb).unwrap();
    }
    drop(input);
    assert!(encoder.wait().unwrap().success());
}
