use std::io::{self, Read};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui::Context;

use super::library::{Server, TrackSource};
use crate::Process;
use crate::media::MediaInput;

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
        TrackSource::File(path) => MediaInput::local(std::fs::canonicalize(path).ok()?),
    };
    let mut command = crate::platform::command("ffmpeg");
    command.env_remove("EMBY_TOKEN").args([
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-threads",
        "1",
        "-filter_threads",
        "1",
    ]);
    input.add_input(&mut command);
    command
        .args([
            "-map",
            "0:a:0",
            "-ac",
            "2",
            "-ar",
            "8000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ])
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
    let peaks = read_peaks(stdout);
    let mut process = decoder.lock().unwrap().child.take()?;
    let peaks = peaks.ok()?;
    process.wait("de l’analyse de la forme d’onde").ok()?;
    Some(peaks)
}

fn read_peaks(mut pcm: impl Read) -> io::Result<Vec<f32>> {
    const MAX_PEAKS: usize = 4096;
    // 20 ms at 8 kHz, counting both channels to retain peaks even out of phase.
    let mut window = 320;
    let mut in_window = 0;
    let mut peak = 0;
    let mut peaks = Vec::new();
    let mut bytes = [0; 8192];
    let mut carry = 0;
    loop {
        let read = pcm.read(&mut bytes[carry..])?;
        if read == 0 {
            break;
        }
        let count = carry + read;
        for sample in bytes[..count].chunks_exact(2) {
            peak = peak.max(i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs());
            in_window += 1;
            if in_window == window {
                peaks.push(peak);
                peak = 0;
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
        carry = count % 2;
        if carry != 0 {
            bytes[0] = bytes[count - 1];
        }
    }
    if in_window > 0 {
        peaks.push(peak);
    }
    let max = f32::from(peaks.iter().copied().max().unwrap_or(1).max(1));
    Ok(peaks
        .into_iter()
        .map(|peak| f32::from(peak) / max)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_preserves_channel_peaks_and_a_partial_final_window() {
        let mut pcm = vec![0; 320 * 2];
        pcm[2..4].copy_from_slice(&(-16_384i16).to_le_bytes());
        pcm.extend_from_slice(&[0, 0]);
        pcm.extend_from_slice(&i16::MIN.to_le_bytes());
        assert_eq!(read_peaks(pcm.as_slice()).unwrap(), [0.5, 1.0]);
    }

    #[test]
    fn long_waveform_keeps_its_peaks_when_time_bins_are_combined() {
        let mut pcm = vec![0; (4096 * 320 + 2) * 2];
        let second_window = 320 * 2;
        pcm[second_window..second_window + 2].copy_from_slice(&100i16.to_le_bytes());
        let last_sample = pcm.len() - 2;
        pcm[last_sample..].copy_from_slice(&200i16.to_le_bytes());
        let peaks = read_peaks(pcm.as_slice()).unwrap();
        assert_eq!(peaks.len(), 2049);
        assert_eq!(peaks[0], 0.5);
        assert_eq!(peaks[2048], 1.0);
    }
}
