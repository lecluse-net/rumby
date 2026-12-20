use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui::Context;

use super::library::{Server, TrackSource};
use crate::Process;
use crate::media::MediaInput;

const PEAK_KEY: &str = "lavfi.astats.Overall.Peak_level";

#[derive(Default)]
pub(super) struct Waveform {
    source: Option<TrackSource>,
    pending: Option<Analysis>,
    peaks: Vec<f32>,
}

impl Waveform {
    pub fn load(&mut self, source: &TrackSource, server: Option<&Server>, ctx: &Context) {
        if self.source.as_ref() == Some(source)
            && (self.pending.is_some() || !self.peaks.is_empty())
        {
            return;
        }
        *self = Self::default();
        let source = source.clone();
        self.source = Some(source.clone());
        let emby = server.map(|server| server.emby.clone());
        let ctx = ctx.clone();
        let (send, result) = mpsc::channel();
        let decoder = Arc::new(Mutex::new(Decoder::default()));
        let worker_decoder = decoder.clone();
        if thread::Builder::new()
            .name("rumby-waveform".into())
            .spawn(move || {
                let peaks = decode(&source, emby, &worker_decoder);
                if send.send(peaks).is_ok() {
                    ctx.request_repaint();
                }
            })
            .is_ok()
        {
            self.pending = Some(Analysis { decoder, result });
        }
    }

    pub fn poll(&mut self) {
        let Some(analysis) = &self.pending else {
            return;
        };
        match analysis.result.try_recv() {
            Ok(peaks) => self.peaks = peaks.unwrap_or_default(),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
        }
        self.pending = None;
    }

    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }
}

struct Analysis {
    decoder: Arc<Mutex<Decoder>>,
    result: Receiver<Option<Vec<f32>>>,
}

#[derive(Default)]
struct Decoder {
    cancelled: bool,
    child: Option<Process>,
}

impl Drop for Analysis {
    fn drop(&mut self) {
        let mut decoder = self.decoder.lock().unwrap();
        decoder.cancelled = true;
        if let Some(child) = &mut decoder.child {
            let _ = child.0.kill();
        }
    }
}

fn decode(
    source: &TrackSource,
    emby: Option<crate::source::Emby>,
    decoder: &Mutex<Decoder>,
) -> Option<Vec<f32>> {
    if decoder.lock().unwrap().cancelled {
        return None;
    }
    let input = match source {
        TrackSource::Emby(id) => MediaInput::emby(emby?, id).ok()?,
        TrackSource::Remote(source, id) => {
            MediaInput::remote(super::sources::resolve(source, id).ok()?).ok()?
        }
        TrackSource::File(path) => MediaInput::local(std::fs::canonicalize(path).ok()?),
    };
    let mut command = crate::platform::command("ffmpeg");
    command.env_remove("EMBY_TOKEN").args([
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "1",
        "-filter_threads",
        "1",
    ]);
    input.add_input(&mut command);
    peak_report(&mut command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let mut process = Process::start(&mut command).ok()?;
    let stdout = process.0.stdout.take()?;
    {
        let mut decoder = decoder.lock().unwrap();
        if decoder.cancelled {
            return None;
        }
        decoder.child = Some(process);
    }
    let peaks = read_peaks(BufReader::new(stdout));
    let mut process = decoder.lock().unwrap().child.take()?;
    let peaks = peaks.ok()?;
    process.wait("de l’analyse de la forme d’onde").ok()?;
    Some(peaks)
}

fn peak_report(command: &mut Command) -> &mut Command {
    // Measure peaks in each block across the original channels, before any resampling
    // or conversion to integer PCM that could round off or clip the highest samples.
    command
        .args(["-map", "0:a:0", "-af"])
        .arg(format!(
            "asetnsamples=n=256:p=0,astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=Peak_level,ametadata=mode=print:key={PEAK_KEY}:file=-"
        ))
        .args(["-c:a", "pcm_f32le", "-f", "null", "-"])
}

fn read_peaks(mut report: impl BufRead) -> io::Result<Vec<f32>> {
    const MAX_PEAKS: usize = 4096;
    let mut window = 1;
    let mut in_window = 0;
    let mut peak = f32::NEG_INFINITY;
    let mut peaks: Vec<f32> = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        if report.read_line(&mut line)? == 0 {
            break;
        }
        let Some((PEAK_KEY, value)) = line.trim_end().split_once('=') else {
            continue;
        };
        if let Ok(value) = value.parse::<f32>()
            && value.is_finite()
        {
            peak = peak.max(value);
        }
        in_window += 1;
        if in_window == window {
            peaks.push(peak);
            peak = f32::NEG_INFINITY;
            in_window = 0;
            if peaks.len() == MAX_PEAKS {
                // Widen all time bins equally so memory stays bounded on long tracks.
                for index in 0..MAX_PEAKS / 2 {
                    peaks[index] = peaks[2 * index].max(peaks[2 * index + 1]);
                }
                peaks.truncate(MAX_PEAKS / 2);
                window *= 2;
            }
        }
    }
    if in_window > 0 {
        peaks.push(peak);
    }
    let max_db = peaks.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if max_db.is_finite() {
        for peak in &mut peaks {
            // Convert relative dB back to linear amplitude for the displayed height.
            *peak = 10.0_f32.powf((*peak - max_db) / 20.0);
        }
    } else {
        peaks.fill(0.0);
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn waveform_scales_quiet_tracks_and_retains_silent_bins() {
        let report = format!(
            "frame:0\n{PEAK_KEY}=-inf\nframe:1\n{PEAK_KEY}=-36.020600\nframe:2\n{PEAK_KEY}=-30\n"
        );
        let peaks = read_peaks(report.as_bytes()).unwrap();
        assert_eq!(peaks.len(), 3);
        assert_eq!(peaks[0], 0.0);
        assert!((peaks[1] - 0.5).abs() < 1e-6);
        assert_eq!(peaks[2], 1.0);
        let silent = format!("{PEAK_KEY}=-inf\n{PEAK_KEY}=-inf\n");
        assert_eq!(read_peaks(silent.as_bytes()).unwrap(), [0.0, 0.0]);
    }

    #[test]
    fn long_waveform_keeps_its_peaks_when_time_bins_are_combined() {
        let mut report = Vec::new();
        for index in 0..4097 {
            let db = match index {
                1 => "-6.020600",
                4096 => "0",
                _ => "-inf",
            };
            writeln!(report, "{PEAK_KEY}={db}").unwrap();
        }
        let peaks = read_peaks(report.as_slice()).unwrap();
        assert_eq!(peaks.len(), 2049);
        assert!((peaks[0] - 0.5).abs() < 1e-6);
        assert_eq!(peaks[2048], 1.0);
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn ffmpeg_reports_native_channel_peaks_above_full_scale_without_clipping() {
        let mut command = crate::platform::command("ffmpeg");
        command.args([
            "-nostdin", "-v", "error", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0",
        ]);
        let mut child = peak_report(&mut command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let mut pcm = vec![0; (256 * 3 + 1) * 2 * 4];
        for (frame, channel, value) in [(0, 1, 0.5_f32), (256, 0, 1.5), (256 * 3, 1, -2.0)] {
            let offset = (frame * 2 + channel) * 4;
            pcm[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        child.stdin.take().unwrap().write_all(&pcm).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let peaks = read_peaks(output.stdout.as_slice()).unwrap();
        assert_eq!(peaks.len(), 4);
        for (actual, expected) in peaks.into_iter().zip([0.25, 0.75, 0.0, 1.0]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }
}
