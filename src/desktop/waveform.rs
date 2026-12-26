use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui::Context;

use super::library::{Lyric, Server, TrackSource, embedded_lyrics};
use crate::Process;
use crate::media::MediaInput;

const PEAK_KEY: &str = "lavfi.astats.Overall.Peak_level";

#[derive(Default)]
pub(super) struct TrackAnalysis {
    source: Option<TrackSource>,
    deferred: bool,
    pending: Option<Pending>,
    peaks: Vec<f32>,
    lyrics: Option<Vec<Lyric>>,
}

impl TrackAnalysis {
    pub fn select(&mut self, source: &TrackSource, ctx: &Context) {
        if self.source.as_ref() == Some(source)
            && (self.deferred || self.pending.is_some() || !self.peaks.is_empty())
        {
            return;
        }
        *self = Self::default();
        self.source = Some(source.clone());
        // The waveform pass reads the whole original. Give the player the link
        // to itself for probing and filling its initial PCM buffer.
        if matches!(source, TrackSource::File(_)) {
            self.load(source.clone(), None, ctx);
        } else {
            self.deferred = true;
        }
    }

    pub fn playback_started(&mut self, server: Option<&Server>, ctx: &Context) {
        if self.deferred
            && let Some(source) = self.source.clone()
        {
            self.deferred = false;
            self.load(source, server, ctx);
        }
    }

    fn load(&mut self, source: TrackSource, server: Option<&Server>, ctx: &Context) {
        let emby = server.map(|server| server.emby.clone());
        let ctx = ctx.clone();
        let (send, result) = mpsc::channel();
        let decoder = Arc::new(Mutex::new(Decoder::default()));
        let worker_decoder = decoder.clone();
        if thread::Builder::new()
            .name("rumby-waveform".into())
            .spawn(move || {
                let early = send.clone();
                let repaint = ctx.clone();
                let peaks = decode(&source, emby, &worker_decoder, move |lyrics| {
                    if early.send(Update::Lyrics(lyrics)).is_ok() {
                        repaint.request_repaint();
                    }
                });
                if send.send(Update::Peaks(peaks)).is_ok() {
                    ctx.request_repaint();
                }
            })
            .is_ok()
        {
            self.pending = Some(Pending { decoder, result });
        } else {
            self.finish();
        }
    }

    pub fn set_local_lyrics(&mut self, lyrics: Vec<Lyric>) {
        // Server artwork can arrive after the lyrics and must not clear them.
        if matches!(self.source, Some(TrackSource::File(_))) {
            self.lyrics = Some(lyrics);
        }
    }

    pub fn poll(&mut self) {
        while let Some(pending) = &self.pending {
            match pending.result.try_recv() {
                Ok(Update::Lyrics(lyrics)) => self.lyrics = Some(lyrics),
                Ok(Update::Peaks(peaks)) => {
                    self.peaks = peaks.unwrap_or_default();
                    self.finish();
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.finish(),
            }
        }
    }

    fn finish(&mut self) {
        self.pending = None;
        if !matches!(self.source, Some(TrackSource::File(_))) {
            self.lyrics.get_or_insert_default();
        }
    }

    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }

    pub fn lyrics(&self) -> Option<&[Lyric]> {
        self.lyrics.as_deref()
    }
}

enum Update {
    Lyrics(Vec<Lyric>),
    Peaks(Option<Vec<f32>>),
}

struct Pending {
    decoder: Arc<Mutex<Decoder>>,
    result: Receiver<Update>,
}

#[derive(Default)]
struct Decoder {
    cancelled: bool,
    child: Option<Process>,
}

impl Drop for Pending {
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
    on_lyrics: impl FnOnce(Vec<Lyric>) + Send + 'static,
) -> Option<Vec<f32>> {
    if decoder.lock().unwrap().cancelled {
        return None;
    }
    // The waveform pass already reads the original stream from byte zero.
    // Deliver its lyrics immediately, before FFmpeg has decoded the whole track.
    let remote = |request| {
        MediaInput::remote_with_inspector(
            request,
            Some(Box::new(move |input| on_lyrics(embedded_lyrics(input)))),
        )
        .ok()
    };
    let input = match source {
        TrackSource::Emby(id) => remote(emby?.audio_request(id).ok()?)?,
        TrackSource::Remote(source, id) => remote(super::sources::resolve(source, id).ok()?)?,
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
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    #[test]
    fn lyrics_follow_the_track_even_if_the_cover_or_waveform_finishes_later() {
        let (send, result) = mpsc::channel();
        let mut analysis = TrackAnalysis {
            source: Some(TrackSource::Remote("library".into(), "first".into())),
            pending: Some(Pending {
                decoder: Default::default(),
                result,
            }),
            ..Default::default()
        };
        send.send(Update::Lyrics(vec![Lyric {
            time: None,
            text: "First".into(),
        }]))
        .unwrap();
        analysis.poll();
        analysis.set_local_lyrics(Vec::new());
        assert_eq!(analysis.lyrics.as_ref().unwrap()[0].text, "First");
        assert!(analysis.peaks().is_empty());

        analysis.select(&TrackSource::File("".into()), &Context::default());
        assert!(analysis.lyrics.is_none());
        assert!(send.send(Update::Lyrics(Vec::new())).is_err());
        analysis.set_local_lyrics(vec![Lyric {
            time: Some(1.0),
            text: "Second".into(),
        }]);
        analysis.finish();
        assert_eq!(analysis.lyrics.as_ref().unwrap()[0].text, "Second");
    }

    #[test]
    fn missing_server_lyrics_finish_without_affecting_the_waveform() {
        let (send, result) = mpsc::channel();
        let mut analysis = TrackAnalysis {
            source: Some(TrackSource::Emby("song".into())),
            pending: Some(Pending {
                decoder: Default::default(),
                result,
            }),
            ..Default::default()
        };
        send.send(Update::Peaks(Some(vec![0.5, 1.0]))).unwrap();
        analysis.poll();
        assert!(analysis.lyrics.unwrap().is_empty());
        assert_eq!(analysis.peaks, [0.5, 1.0]);
    }

    #[test]
    #[ignore = "requires curl, FFmpeg and loopback TCP"]
    fn server_lyrics_arrive_before_the_waveform_from_one_request() {
        let audio = crate::platform::command("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=44100:cl=mono:d=1",
                "-metadata",
                "LYRICS=[00:00.25]Test",
                "-metadata_header_padding",
                "8192",
                "-f",
                "flac",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(audio.status.success());
        let audio = audio.stdout;
        // Hold back even the end of the FLAC metadata until the text is visible.
        let (start, end) = audio.split_at(256);
        for chunked in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let server = Server::from_settings(
                &format!("http://{}", listener.local_addr().unwrap()),
                "test",
                "",
            )
            .unwrap();
            let mut analysis = TrackAnalysis::default();
            let source = TrackSource::Emby("song".into());
            let ctx = Context::default();
            analysis.select(&source, &ctx);
            assert!(analysis.pending.is_none());
            analysis.playback_started(Some(&server), &ctx);
            let deadline = Instant::now() + Duration::from_secs(8);
            let wait = || {
                assert!(Instant::now() < deadline, "analysis timed out");
                thread::sleep(Duration::from_millis(5));
            };
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => wait(),
                    Err(err) => panic!("{err}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = BufReader::new(&stream).lines();
            assert!(
                request
                    .next()
                    .unwrap()
                    .unwrap()
                    .starts_with("GET /Audio/song/stream?Static=true ")
            );
            for line in request {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            if chunked {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
                    start.len()
                )
                .unwrap();
            } else {
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{0}/{1}\r\nContent-Length: {1}\r\n\r\n", audio.len() - 1, audio.len()).unwrap();
            }
            stream.write_all(start).unwrap();
            if chunked {
                stream.write_all(b"\r\n").unwrap();
            }
            while analysis.lyrics.is_none() {
                wait();
                analysis.poll();
            }
            let lyrics = analysis.lyrics.as_ref().unwrap();
            assert_eq!(lyrics[0].text, "Test");
            assert_eq!(lyrics[0].time, Some(0.25));
            assert!(analysis.pending.is_some());
            if chunked {
                write!(stream, "{:x}\r\n", end.len()).unwrap();
            }
            stream.write_all(end).unwrap();
            if chunked {
                stream.write_all(b"\r\n0\r\n\r\n").unwrap();
            }
            drop(stream);
            while analysis.pending.is_some() {
                wait();
                analysis.poll();
            }
            assert!(!analysis.peaks().is_empty());
            analysis.select(&source, &ctx);
            analysis.playback_started(Some(&server), &ctx);
            assert_eq!(analysis.lyrics.as_ref().unwrap()[0].time, Some(0.25));
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
    }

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
