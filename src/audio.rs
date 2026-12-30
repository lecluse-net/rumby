#[cfg(all(feature = "desktop", not(any(windows, target_os = "macos"))))]
use std::io::Write;
#[cfg(not(any(windows, target_os = "macos")))]
use std::io::{self, BufRead, BufReader, Read};
use std::process::{Command, Stdio};
#[cfg(not(any(windows, target_os = "macos")))]
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
#[cfg(not(any(windows, target_os = "macos")))]
use std::thread;
#[cfg(not(any(windows, target_os = "macos")))]
use std::time::Duration;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub use macos::play;
mod buffer;
#[cfg(feature = "desktop")]
mod effects;
mod sequence;
#[cfg(feature = "desktop")]
pub(crate) use effects::{BANDS, Effects, Gain};
mod meter;
pub(crate) const SPECTRUM_BANDS: usize = 18;
#[cfg(any(windows, test))]
mod quantize;
#[cfg(any(windows, test))]
mod rates;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
use crate::Process;
use crate::media::MediaInput;
use crate::{Options, Result};

#[cfg(not(any(windows, target_os = "macos")))]
const PIPEWIRE_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const RESAMPLE_HEADROOM_DB: u32 = 4;

#[derive(Default)]
pub struct AudioFormat {
    pub codec: String,
    pub rate: u32,
    pub bits: u8,
    pub channels: u8,
    pub duration: f64,
    pub bitrate: u64,
    pub bpm: f64,
    pub container: String,
}

impl AudioFormat {
    pub(crate) fn report(&self) {
        println!(
            "@source {} {} {} {} {:.6}",
            self.codec, self.rate, self.bits, self.channels, self.duration
        );
        println!(
            "@technical {} {} {} {} {} {} {}",
            self.codec,
            self.rate,
            self.channels,
            self.bits,
            self.bitrate,
            self.bpm,
            if self.container.is_empty() {
                "-"
            } else {
                &self.container
            }
        );
    }
    pub fn probe(input: &MediaInput) -> Result<Self> {
        let mut probe = crate::platform::command("ffprobe");
        probe.env_remove("EMBY_TOKEN").args([
            "-hide_banner", "-v", "error", "-select_streams", "a:0",
            "-show_entries", "stream=codec_name,sample_rate,channels,bits_per_raw_sample,bits_per_sample,duration,bit_rate:stream_tags=BPM,TBPM,TEMPO:format=duration,bit_rate,format_name:format_tags=BPM,TBPM,TEMPO",
            "-of", "default=noprint_wrappers=1",
        ]);
        input.add_input(&mut probe);
        let result = probe
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()?;
        crate::check_status(result.status, "de l’analyse audio FFmpeg")?;
        Self::from_probe(&String::from_utf8_lossy(&result.stdout))
    }

    fn from_probe(report: &str) -> Result<Self> {
        let mut format = Self::default();
        for (field, value) in report.lines().filter_map(|line| line.split_once('=')) {
            match field {
                "codec_name" => format.codec = value.to_ascii_uppercase(),
                "sample_rate" => format.rate = value.parse().unwrap_or_default(),
                "channels" => format.channels = value.parse().unwrap_or_default(),
                "bit_rate" if format.bitrate == 0 => {
                    format.bitrate = value.parse().unwrap_or_default()
                }
                "format_name" => format.container = value.to_string(),
                tag if matches!(
                    tag.to_ascii_lowercase().as_str(),
                    "tag:bpm" | "tag:tbpm" | "tag:tempo"
                ) =>
                {
                    if let Ok(bpm) = value.trim().replace(',', ".").parse::<f64>()
                        && bpm.is_finite()
                        && bpm > 0.0
                    {
                        format.bpm = bpm;
                    }
                }
                "bits_per_sample" | "bits_per_raw_sample" => {
                    format.bits = format.bits.max(value.parse().unwrap_or_default());
                }
                "duration" if format.duration == 0.0 => {
                    if let Ok(value) = value.parse::<f64>()
                        && value.is_finite()
                        && value > 0.0
                    {
                        format.duration = value;
                    }
                }
                _ => {}
            }
        }
        if format.codec.is_empty() || format.rate == 0 || format.channels == 0 {
            return Err("FFmpeg n’a trouvé aucune piste audio lisible dans la source.".into());
        }
        Ok(format)
    }
}

pub struct OutputFormat {
    pub rate: u32,
    resampler: Option<Resampler>,
    wide_pcm: bool,
}

#[derive(Clone, Copy)]
enum Resampler {
    Soxr,
    #[cfg(any(windows, target_os = "macos", test))]
    Kaiser,
}

impl Resampler {
    fn preferred() -> Self {
        #[cfg(any(windows, target_os = "macos"))]
        if !crate::platform::command("ffmpeg")
            .env_remove("EMBY_TOKEN")
            .args(["-hide_banner", "-buildconf"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|output| output.status.success() && ffmpeg_has_soxr(&output.stdout))
        {
            return Self::Kaiser;
        }
        Self::Soxr
    }

    fn filter(self, rate: u32) -> String {
        let settings = match self {
            Self::Soxr => "resampler=soxr:precision=33",
            #[cfg(any(windows, target_os = "macos", test))]
            Self::Kaiser => {
                "resampler=swr:filter_type=kaiser:filter_size=256:kaiser_beta=14:phase_shift=12:exact_rational=1:cutoff=0.97"
            }
        };
        // Interpolated peaks can exceed full scale even when the source PCM does not.
        format!(
            "volume=-{RESAMPLE_HEADROOM_DB}dB:precision=double,aresample={rate}:tsf=dblp:{settings}"
        )
    }
}

#[cfg(any(windows, target_os = "macos", test))]
fn ffmpeg_has_soxr(build_config: &[u8]) -> bool {
    build_config
        .split(u8::is_ascii_whitespace)
        .any(|flag| flag == b"--enable-libsoxr")
}

impl OutputFormat {
    pub fn new(source: &AudioFormat, fixed_rate: Option<u32>) -> Self {
        let rate = fixed_rate.unwrap_or(source.rate);
        Self {
            rate,
            resampler: (rate != source.rate).then(Resampler::preferred),
            wide_pcm: fixed_rate.is_some() || source.bits == 0 || source.bits > 16,
        }
    }

    pub fn bits(&self) -> u8 {
        if self.wide_pcm { 32 } else { 16 }
    }

    pub fn resamples(&self) -> bool {
        self.resampler.is_some()
    }

    #[cfg(windows)]
    fn precision(&self, source: &AudioFormat) -> u16 {
        if self.resamples() || source.bits == 0 || source.codec.starts_with("PCM_F") {
            self.bits().into()
        } else {
            source.bits.min(self.bits()).into()
        }
    }

    pub fn processing(&self) -> String {
        let algorithm = match self.resampler {
            Some(Resampler::Soxr) => "SoXR · précision 33 bits",
            #[cfg(any(windows, target_os = "macos", test))]
            Some(Resampler::Kaiser) => "FFmpeg SWR · Kaiser 256",
            None => return "fréquence source conservée".into(),
        };
        format!("rééchantillonné avec {algorithm} · marge {RESAMPLE_HEADROOM_DB} dB")
    }
}

fn decoder(input: &MediaInput, output: &OutputFormat, start: f64, _source_rate: u32) -> Command {
    let (codec, muxer) = match (output.wide_pcm, cfg!(target_endian = "little")) {
        (true, true) => ("pcm_s32le", "s32le"),
        (true, false) => ("pcm_s32be", "s32be"),
        (false, true) => ("pcm_s16le", "s16le"),
        (false, false) => ("pcm_s16be", "s16be"),
    };
    let mut command = crate::platform::command("ffmpeg");
    command
        .env_remove("EMBY_TOKEN")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if start > 0.0 {
        command.args(["-ss", &format!("{start:.6}")]);
    }
    input.add_input(&mut command);
    command.args(["-map", "0:a:0"]);
    #[cfg(feature = "desktop")]
    let mut filters = std::env::var("RUMBY_EFFECTS")
        .ok()
        .and_then(|s| serde_json::from_str::<Effects>(&s).ok())
        .unwrap_or_default()
        .filters(output.rate.min(_source_rate));
    #[cfg(not(feature = "desktop"))]
    let mut filters = Vec::new();
    if let Some(resampler) = output.resampler {
        filters.push(resampler.filter(output.rate));
    }
    if !filters.is_empty() {
        command.arg("-af").arg(filters.join(","));
    }
    command
        .args(["-c:a", codec, "-f", muxer, "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    command
}

#[cfg(not(any(windows, target_os = "macos")))]
fn pipewire_stream(rate: u32, channels: u8, pcm: &str, target: Option<&str>) -> Command {
    let mut command = crate::platform::command("pw-play");
    command.env("LC_ALL", "C").env_remove("EMBY_TOKEN").args([
        "--raw",
        "--verbose",
        "--format",
        pcm,
        "--rate",
        &rate.to_string(),
        "--channels",
        &channels.to_string(),
    ]);
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    command
}

#[cfg(not(any(windows, target_os = "macos")))]
fn fix_stream_rate(command: &mut Command, properties: &mut String, rate: u32) {
    // PipeWire applies these inherited overrides after the stream properties.
    command
        .env_remove("PIPEWIRE_QUANTUM")
        .env_remove("PIPEWIRE_RATE");
    properties.push_str(&format!(" node.force-rate = {rate}"));
}

#[cfg(not(any(windows, target_os = "macos")))]
fn pipewire(source: &AudioFormat, output: &OutputFormat, options: &Options) -> Command {
    let pcm = if output.wide_pcm { "s32" } else { "s16" };
    let mut command = pipewire_stream(output.rate, source.channels, pcm, options.target.as_deref());
    let mut properties = String::from("{ application.name = Rumby");
    if options.rate.is_some() || options.wait_output {
        fix_stream_rate(&mut command, &mut properties, output.rate);
    }
    if options.target.is_some() {
        properties.push_str(" node.dont-fallback = true node.dont-reconnect = true");
    }
    if options.shared {
        properties.push_str(" resample.quality = 14");
    } else {
        properties.push_str(" resample.disable = true");
    }
    properties.push_str(" }");
    command.args(["--properties", &properties, "-"]);
    command
}

#[cfg(all(feature = "desktop", not(any(windows, target_os = "macos"))))]
pub(crate) fn keep_output_open(rate: u32, target: Option<&str>) -> Result<Process> {
    let mut command = pipewire_stream(rate, 2, "s32", target);
    let mut properties = String::from(
        r#"{ application.name = Rumby node.name = rumby-clock media.name = "Horloge Rumby""#,
    );
    fix_stream_rate(&mut command, &mut properties, rate);
    if target.is_some() {
        properties.push_str(" node.dont-fallback = true node.dont-reconnect = true");
    }
    properties.push_str(" }");
    let mut clock = Process::start(
        command
            .args(["--properties", &properties, "--volume", "0", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )?;
    let mut input = clock.0.stdin.take().unwrap();
    // A parent-owned pipe stops the silent stream when the graphical player exits.
    thread::Builder::new()
        .name("rumby-audio-clock".into())
        .spawn(move || {
            let silence = [0; 16_384];
            while input.write_all(&silence).is_ok() {}
        })?;
    Ok(clock)
}

#[cfg(not(any(windows, target_os = "macos")))]
struct PcmRead<R> {
    decoded: R,
    read_activity: Arc<AtomicUsize>,
}

#[cfg(not(any(windows, target_os = "macos")))]
impl<R: Read> Read for PcmRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_activity.fetch_add(1, Ordering::Relaxed);
        let result = self.decoded.read(buf);
        self.read_activity.fetch_add(1, Ordering::Relaxed);
        result
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn play(
    input: &MediaInput,
    source: &AudioFormat,
    output: OutputFormat,
    options: &Options,
) -> Result<()> {
    let buffered = sequence::Sequence::open(input, source, &output, options)?;
    let mut player = Process::start(
        pipewire(source, &output, options)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let read_activity = Arc::new(AtomicUsize::new(0));
    let mut decoded = PcmRead {
        decoded: buffered,
        read_activity: read_activity.clone(),
    };
    let mut sink = player.0.stdin.take().unwrap();
    let metering = options.meter;
    let channels = source.channels;
    let sample_bytes = output.bits() / 8;
    let rate = output.rate;
    let transfer = thread::Builder::new()
        .name("rumby-pcm-transfer".into())
        .spawn(move || {
            if metering {
                let mut sink =
                    meter::MeteredSink::new(sink, rate, channels, sample_bytes, meter::levels);
                io::copy(&mut decoded, &mut sink)
            } else {
                io::copy(&mut decoded, &mut sink)
            }
        })?;
    wait_pipewire(
        &mut player,
        output.rate,
        options,
        input.is_remote().then_some(read_activity.as_ref()),
    )?;
    transfer
        .join()
        .map_err(|_| "Le transfert audio vers PipeWire a été interrompu.")??;
    Ok(())
}

fn check_decoded_duration(decoded: f64, remaining: f64) -> Result<()> {
    if decoded == 0.0 {
        return Err("Le flux audio s’est fermé avant de fournir du son.".into());
    }
    // A valid short clip or a seek close to the end can drain immediately.
    if remaining >= 5.0 && decoded < 2.0 {
        return Err(format!(
            "Flux audio interrompu après {decoded:.1} s sur {remaining:.1} s attendues."
        )
        .into());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn wait_pipewire(
    player: &mut Process,
    requested_rate: u32,
    options: &Options,
    remote_reads: Option<&AtomicUsize>,
) -> Result<()> {
    let (send, receive) = mpsc::channel();
    let diagnostics = player.0.stderr.take().unwrap();
    let verbose = options.verbose;
    let report = thread::Builder::new().spawn(move || {
        for line in BufReader::new(diagnostics)
            .lines()
            .map_while(|line| line.ok())
        {
            if verbose || line.contains("error") || line.ends_with(" unconnected") {
                eprintln!("{line}");
            }
            if (line.starts_with("stream time:") || line == "stream drained")
                && send.send(line).is_err()
            {
                break;
            }
        }
    })?;

    let mut graph_rate = None;
    let mut drained = false;
    loop {
        let activity_before = remote_reads.map(|activity| activity.load(Ordering::Relaxed));
        match receive.recv_timeout(PIPEWIRE_IDLE_TIMEOUT) {
            Ok(line) if line == "stream drained" => drained = true,
            Ok(line) => {
                if let Some(rate) = line
                    .split_whitespace()
                    .find_map(|part| part.strip_prefix("rate:1/"))
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|&rate| rate != 0)
                {
                    if options.events
                        && let Some(ticks) = line
                            .split_whitespace()
                            .find_map(|part| part.strip_prefix("ticks:"))
                    {
                        println!("@clock {rate} {ticks}");
                    }
                    if graph_rate != Some(rate) {
                        println!("Horloge du graphe PipeWire observée : {rate} Hz");
                        if !options.shared && rate != requested_rate {
                            return Err(format!("PipeWire fonctionne à {rate} Hz. La lecture demande {requested_rate} Hz. Choisir --rate {rate} ou activer --shared.").into());
                        }
                        graph_rate = Some(rate);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            // An odd counter means the output is waiting for PCM. A changed counter covers
            // an input stall that ended just before the audio timeout fired.
            Err(mpsc::RecvTimeoutError::Timeout)
                if remote_reads.is_some_and(|activity| {
                    let current = activity.load(Ordering::Relaxed);
                    current % 2 != 0 || Some(current) != activity_before
                }) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err("Le flux PipeWire n’avance plus. Vérifier la sortie sélectionnée et les fréquences autorisées. Pour une écoute partagée, essayer --shared.".into());
            }
        }
    }
    report
        .join()
        .map_err(|_| "Diagnostics PipeWire interrompus.")?;
    player.wait("de la lecture PipeWire")?;
    if !drained {
        return Err("PipeWire a fermé le flux avant la fin de la lecture.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_abnormally_short_audio_is_not_a_completed_track() {
        assert!(check_decoded_duration(0.0, 0.0).is_err());
        assert!(check_decoded_duration(0.22, 386.9).is_err());
        assert!(check_decoded_duration(0.22, 0.22).is_ok());
        assert!(check_decoded_duration(0.22, 0.0).is_ok());
        assert!(check_decoded_duration(386.9, 386.9).is_ok());
    }

    #[test]
    fn keeps_pcm_resolution_and_probes_formats_without_a_fixed_bit_depth() {
        let flac = AudioFormat::from_probe(
            "codec_name=flac\nsample_rate=96000\nchannels=2\nbits_per_raw_sample=24\nduration=2.0",
        )
        .unwrap();
        assert_eq!(
            (flac.rate, flac.bits, flac.channels, flac.duration),
            (96_000, 24, 2, 2.0)
        );
        assert_eq!(OutputFormat::new(&flac, None).bits(), 32);
        let mp3 = AudioFormat::from_probe("codec_name=mp3\nsample_rate=44100\nchannels=2\nbits_per_sample=0\nduration=N/A\nduration=32.0").unwrap();
        assert_eq!(
            (mp3.codec.as_str(), mp3.rate, mp3.bits, mp3.duration),
            ("MP3", 44_100, 0, 32.0)
        );
        assert_eq!(OutputFormat::new(&mp3, None).bits(), 32);
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn fixed_output_ignores_an_inherited_pipewire_rate_override() {
        let options = Options::parse(
            ["file", "test.wav", "--rate", "192000", "--shared"]
                .into_iter()
                .map(Into::into),
        )
        .unwrap()
        .unwrap();
        let source = AudioFormat {
            rate: 44_100,
            channels: 2,
            ..Default::default()
        };
        let output = OutputFormat::new(&source, options.rate);
        let command = pipewire(&source, &output, &options);
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == "PIPEWIRE_QUANTUM" && value.is_none())
        );
        assert!(
            command
                .get_args()
                .any(|arg| arg.to_string_lossy().contains("node.force-rate = 192000"))
        );
        assert!(
            command
                .get_args()
                .any(|arg| arg.to_string_lossy().contains("resample.quality = 14"))
        );
    }

    #[test]
    fn fixed_rate_bypasses_sox_when_source_matches() {
        let source = AudioFormat {
            rate: 192_000,
            bits: 16,
            channels: 2,
            ..Default::default()
        };
        let input = MediaInput::local("test.wav".into());
        let output = OutputFormat::new(&source, Some(192_000));
        assert!(!output.resamples());
        assert_eq!(output.bits(), 32);
        assert!(
            !decoder(&input, &output, 0.0, source.rate)
                .get_args()
                .any(|arg| arg == "-af")
        );
        assert!(OutputFormat::new(&source, Some(96_000)).resamples());
    }

    #[test]
    fn converted_paths_keep_double_precision_and_headroom() {
        let soxr = Resampler::Soxr.filter(192_000);
        let kaiser = Resampler::Kaiser.filter(192_000);
        for filter in [&soxr, &kaiser] {
            assert!(filter.starts_with("volume=-4dB:precision=double,aresample=192000:tsf=dblp:"));
        }
        assert!(soxr.contains("resampler=soxr:precision=33"));
        assert!(kaiser.contains("filter_type=kaiser:filter_size=256"));
    }

    #[test]
    fn soxr_requires_the_explicit_ffmpeg_build_flag() {
        assert!(ffmpeg_has_soxr(
            b"configuration:\r\n --enable-static\r\n --enable-libsoxr\r\n"
        ));
        assert!(!ffmpeg_has_soxr(
            b"configuration:\n --disable-libsoxr --enable-libsoxr-other"
        ));
    }
}
