use crate::desktop::i18n::{msg, tr};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::{Desktop, Message, Server, Track, TrackSource};
use crate::{Process, Result, media::MediaInput, platform};
use ort::{session::Session, value::Tensor};
use rustfft::{FftPlanner, num_complex::Complex32};
use sha2::{Digest, Sha256};

const HASH: &str = "317554b07fe1ea5279a77f2b1520a41ea4b93432560c4ffd08792c30fddf9adc";
const URL: &str = "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_3.onnx";
const FFT: usize = 6144;
const BINS: usize = FFT / 2;
const HOP: usize = 1024;
const TIME: usize = 256;
const SIZE: usize = (TIME - 1) * HOP;
const EDGE: usize = 16 * HOP;
const STEP: usize = SIZE - 2 * EDGE;

#[derive(Default)]
pub(super) enum Mode {
    #[default]
    Original,
    Preparing(Arc<AtomicUsize>),
    Ready(PathBuf),
}

impl Desktop {
    pub(super) fn instrumental_button(&mut self, ui: &mut eframe::egui::Ui) {
        let Some(track) = self.current.as_ref() else {
            return;
        };
        match &self.instrumental {
            Mode::Original => {
                let hint =
                    tr("Retirer le chant. Premier usage : téléchargement du modèle (64 Mio).");
                if ui.button(tr("Instrumental")).on_hover_text(hint).clicked() {
                    let progress = Arc::new(AtomicUsize::new(0));
                    let job = Arc::downgrade(&progress);
                    self.instrumental = Mode::Preparing(progress);
                    let track = track.clone();
                    let server = self.server.clone();
                    let ctx = ui.ctx().clone();
                    self.background(ui.ctx(), move || {
                        let result =
                            prepare(&track, server.as_ref(), &job, &ctx).map_err(|e| e.to_string());
                        Message::Instrumental(job, result)
                    });
                }
            }
            Mode::Preparing(progress) => {
                let frames = progress.load(Ordering::Relaxed);
                let label = if frames == 0 {
                    tr("Préparation…").into()
                } else {
                    msg!("{} s traitées", [], frames / 44100)
                };
                ui.spinner();
                ui.label(label);
                if ui.button(tr("Annuler")).clicked() {
                    self.instrumental = Mode::Original;
                }
            }
            Mode::Ready(_) => {
                if ui
                    .selectable_label(true, tr("Instrumental"))
                    .on_hover_text(tr("Revenir à l’original"))
                    .clicked()
                {
                    self.instrumental = Mode::Original;
                    if self.playback.running() {
                        self.restart(self.playback.position());
                    }
                }
            }
        }
    }
}

// Keep incomplete files private to this operation until both FFmpeg processes succeed.
struct Partial(PathBuf);
impl Partial {
    fn new(path: &Path) -> Result<Self> {
        let id = getrandom::u64().map_err(|_| tr("Identifiant indisponible"))?;
        Ok(Self(path.with_extension(format!("{id}.part"))))
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn model(root: &Path) -> Result<Vec<u8>> {
    let path = root.join("Inst_HQ_3.onnx");
    let bytes = if path.exists() {
        fs::read(&path)?
    } else {
        let output = platform::command("curl")
            .env_remove("EMBY_TOKEN")
            .args([
                "--proto",
                "=https",
                "-fsSL",
                "--max-time",
                "300",
                "--max-filesize",
                "75000000",
                URL,
            ])
            .output()?;
        if !output.status.success() {
            return Err(tr("Téléchargement du modèle UVR impossible.").into());
        }
        output.stdout
    };
    if format!("{:x}", Sha256::digest(&bytes)) != HASH {
        return Err(msg!("Modèle invalide, supprimer {}", [], path.display()).into());
    }
    if !path.exists() {
        let part = Partial::new(&path)?;
        fs::write(&part.0, &bytes)?;
        fs::rename(&part.0, path)?;
    }
    Ok(bytes)
}

fn prepare(
    track: &Track,
    server: Option<&Server>,
    job: &Weak<AtomicUsize>,
    ctx: &eframe::egui::Context,
) -> Result<PathBuf> {
    let root = platform::cache_root()
        .ok_or(tr("Cache indisponible"))?
        .join("rumby/instrumental");
    fs::create_dir_all(&root)?;
    let mut key = Sha256::new();
    key.update(HASH);
    key.update(serde_json::to_vec(&track.source)?);
    key.update(track.duration.to_le_bytes());
    match &track.source {
        TrackSource::File(path) => {
            let meta = fs::metadata(path)?;
            key.update(fs::canonicalize(path)?.as_os_str().as_encoded_bytes());
            key.update(meta.len().to_le_bytes());
            key.update(format!("{:?}", meta.modified()?));
        }
        TrackSource::Remote(_, _) => {}
        TrackSource::Emby(_) => key.update(server.ok_or(tr("Connecter Emby"))?.account_key()),
    }
    let path = root.join(format!("{:x}.flac", key.finalize()));
    if path.is_file() {
        return Ok(path);
    }
    let bytes = model(&root)?;
    if job.strong_count() == 0 {
        return Err(tr("Annulé").into());
    }
    let mut session = std::panic::catch_unwind(|| -> Result<Session> {
        #[cfg(target_os = "macos")]
        if std::env::var_os("ORT_DYLIB_PATH").is_none() {
            let exe = std::env::current_exe()?;
            let dir = exe.parent().ok_or("Rumby.app")?;
            for lib in [
                dir.join("../Frameworks/libonnxruntime.dylib"),
                "/opt/homebrew/lib/libonnxruntime.dylib".into(),
                "/usr/local/lib/libonnxruntime.dylib".into(),
            ] {
                if lib.is_file() {
                    ort::init_from(lib.to_string_lossy()).commit()?;
                    break;
                }
            }
        }
        #[cfg(target_os = "linux")]
        if std::env::var_os("ORT_DYLIB_PATH").is_none() {
            for name in [
                "/usr/lib/rumby/libonnxruntime.so",
                "libonnxruntime.so",
                "libonnxruntime.so.1.23",
                "libonnxruntime.so.1.22",
            ] {
                let lib = Path::new("/usr/lib/x86_64-linux-gnu").join(name);
                if lib.is_file() {
                    ort::init_from(lib.to_string_lossy()).commit()?;
                    break;
                }
            }
        }
        Ok(Session::builder()?
            .with_intra_threads(4)?
            .commit_from_memory(&bytes)?)
    })
    .map_err(|_| tr("Vérifiez ONNX Runtime ≥ 1.22 et ORT_DYLIB_PATH."))??;
    let input = match &track.source {
        TrackSource::File(path) => MediaInput::local(fs::canonicalize(path)?),
        TrackSource::Remote(source, id) => {
            MediaInput::remote(super::sources::resolve(source, id)?)?
        }
        TrackSource::Emby(id) => MediaInput::emby(server.unwrap().emby.clone(), id)?,
    };
    let mut cmd = platform::command("ffmpeg");
    cmd.env_remove("EMBY_TOKEN")
        .args(["-nostdin", "-v", "error", "-xerror"]);
    input.add_input(&mut cmd);
    let mut decoder = Process::start(
        cmd.args([
            "-map", "0:a:0", "-ac", "2", "-ar", "44100", "-f", "f32le", "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null()),
    )?;
    let part = Partial::new(&path)?;
    let mut encoder = Process::start(
        platform::command("ffmpeg")
            .env_remove("EMBY_TOKEN")
            .args([
                "-nostdin", "-v", "error", "-y", "-f", "f32le", "-ar", "44100", "-ac", "2", "-i",
                "pipe:0", "-f", "flac",
            ])
            .arg(&part.0)
            .stdin(Stdio::piped())
            .stderr(Stdio::null()),
    )?;
    let mut reader = decoder.0.stdout.take().unwrap();
    let mut writer = encoder.0.stdin.take().unwrap();
    let mut frames = 0;
    let mut pcm = vec![0u8; SIZE * 8];
    let mut filled = EDGE * 8;
    while job.strong_count() > 0 {
        while filled < pcm.len() {
            let n = reader.read(&mut pcm[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled <= EDGE * 8 {
            break;
        }
        if filled % 8 != 0 {
            return Err(tr("PCM incomplet").into());
        }
        pcm[filled..].fill(0);
        let count = STEP.min(filled / 8 - EDGE);
        let out = separate(&pcm, |data| {
            let tensor = Tensor::from_array(([1, 4, BINS, TIME], data))?;
            let outputs = session.run(ort::inputs![tensor])?;
            let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
            Ok(values.to_vec())
        })?;
        let mut buffer = Vec::with_capacity(count * 8);
        for value in &out[EDGE * 2..(EDGE + count) * 2] {
            buffer.extend((value * 1.022).clamp(-1., 1.).to_le_bytes());
        }
        writer.write_all(&buffer)?;
        frames += count;
        if let Some(progress) = job.upgrade() {
            progress.store(frames, Ordering::Relaxed);
            ctx.request_repaint();
        }
        if count < STEP {
            break;
        }
        pcm.copy_within(STEP * 8.., 0);
        filled -= STEP * 8;
    }
    if job.strong_count() == 0 {
        return Err(tr("Annulé").into());
    }
    drop(writer);
    decoder.wait(tr("Décodage instrumental"))?;
    encoder.wait(tr("Encodage instrumental"))?;
    if frames == 0 || frames as f64 / 44100. + 2. < track.duration {
        return Err(tr("Piste instrumentale incomplète").into());
    }
    fs::rename(&part.0, &path)?;
    Ok(path)
}

// MDX layout is [left real, left imaginary, right real, right imaginary] × bins × time.
fn separate(pcm: &[u8], infer: impl FnOnce(Vec<f32>) -> Result<Vec<f32>>) -> Result<Vec<f32>> {
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(FFT);
    let inverse = planner.plan_fft_inverse(FFT);
    let window: Vec<_> = (0..FFT)
        .map(|i| (std::f32::consts::PI * i as f32 / FFT as f32).sin().powi(2))
        .collect();
    let mut block = vec![Complex32::default(); FFT];
    let mut data = vec![0.; 4 * BINS * TIME];
    for c in 0..2 {
        for t in 0..TIME {
            for i in 0..FFT {
                let j = (t * HOP + i).abs_diff(BINS);
                let j = if j >= SIZE { 2 * SIZE - 2 - j } else { j };
                let k = j * 8 + c * 4;
                block[i] = Complex32::new(
                    f32::from_le_bytes(pcm[k..k + 4].try_into().unwrap()) * window[i],
                    0.,
                );
            }
            forward.process(&mut block);
            for f in 3..BINS {
                let k = (2 * c * BINS + f) * TIME + t;
                data[k] = block[f].re;
                data[k + BINS * TIME] = block[f].im;
            }
        }
    }
    let data = infer(data)?;
    if data.len() != 4 * BINS * TIME {
        return Err(tr("Dimensions MDX incorrectes").into());
    }
    let mut output = vec![0.; SIZE * 2];
    for c in 0..2 {
        for t in 0..TIME {
            for f in 0..BINS {
                let k = (2 * c * BINS + f) * TIME + t;
                block[f] = Complex32::new(data[k], data[k + BINS * TIME]);
                if f != 0 {
                    block[FFT - f] = block[f].conj();
                }
            }
            block[BINS] = Complex32::default();
            inverse.process(&mut block);
            // Six overlapping periodic Hann windows have squared sum 6 × 3/8.
            for i in 0..FFT {
                let j = t * HOP + i;
                if (BINS..SIZE + BINS).contains(&j) {
                    output[(j - BINS) * 2 + c] += block[i].re * window[i] / (FFT as f32 * 2.25);
                }
            }
        }
    }
    Ok(output)
}

#[test]
fn stereo_round_trip() {
    let mut pcm = Vec::new();
    for i in 0..SIZE {
        let v = (std::f32::consts::TAU * i as f32 / 64.).sin();
        pcm.extend(v.to_le_bytes());
        pcm.extend((-v * 0.25).to_le_bytes());
    }
    let out = separate(&pcm, Ok).unwrap();
    for i in EDGE..SIZE - EDGE {
        let v = (std::f32::consts::TAU * i as f32 / 64.).sin();
        assert!((out[2 * i] - v).abs() < 0.001);
        assert!((out[2 * i + 1] + v * 0.25).abs() < 0.001);
    }
}

#[test]
#[ignore = "Requires RUMBY_TEST_SONG, FFmpeg and ONNX Runtime"]
fn real_model() {
    let track = Track {
        source_id: None,
        source: TrackSource::File(std::env::var_os("RUMBY_TEST_SONG").unwrap().into()),
        playlist_item_id: None,
        title: String::new(),
        artist: String::new(),
        artist_id: None,
        album: String::new(),
        album_id: None,
        cover: None,
        duration: 0.,
    };
    let progress = Arc::new(AtomicUsize::new(0));
    let job = Arc::downgrade(&progress);
    let run = || prepare(&track, None, &job, &Default::default()).unwrap();
    let path = run();
    assert!(path.metadata().unwrap().len() > 0);
    progress.store(0, Ordering::Relaxed);
    assert_eq!(path, run());
    assert_eq!(progress.load(Ordering::Relaxed), 0);
}
