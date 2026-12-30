use crate::desktop::i18n::{msg, tr};
use std::io::Write;
use std::io::{BufRead, BufReader, Read};
#[cfg(not(windows))]
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Instant;

use eframe::egui::{Context, ViewportId};
use serde::{Deserialize, Serialize};

use super::Message;
use super::library::{Server, Track, TrackSource};
use super::meters::{MeterFeed, Rhythm, VuMeters};
use crate::Result;
#[cfg(windows)]
use crate::audio::windows::Backend;
#[cfg(not(any(windows, target_os = "macos")))]
use crate::{Process, audio};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub(super) enum OutputRate {
    Fixed(u32),
    #[cfg(windows)]
    Automatic(AutomaticRate),
    Source,
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AutomaticRate {
    DeviceMax,
}

#[cfg(windows)]
impl OutputRate {
    pub const DEVICE_MAX: Self = Self::Automatic(AutomaticRate::DeviceMax);
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub(super) rate: OutputRate,
    pub gapless: bool,
    pub effects: crate::audio::Effects,
    pub target: String,
    pub shared: bool,
    #[cfg(windows)]
    pub backend: Backend,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            #[cfg(not(any(windows, target_os = "macos")))]
            rate: OutputRate::Fixed(192_000),
            #[cfg(target_os = "macos")]
            rate: OutputRate::Source,
            #[cfg(windows)]
            rate: OutputRate::DEVICE_MAX,
            gapless: true,
            effects: Default::default(),
            target: String::new(),
            shared: false,
            #[cfg(windows)]
            backend: Backend::WasapiExclusive,
        }
    }
}

pub struct Technical {
    pub codec: String,
    pub rate: u32,
    pub channels: u8,
    pub bits: u8,
    pub bitrate: u64,
    pub bpm: f64,
    pub container: String,
}

pub struct Playback {
    ctx: Context,
    active: Option<Active>,
    #[cfg(not(any(windows, target_os = "macos")))]
    clock_hold: Option<ClockHold>,
    pub duration: f64,
    pub technical: Option<Technical>,
    pub paused: bool,
    pub meters: VuMeters,
    offset: f64,
    clock: Option<(f64, Instant)>,
}

#[cfg(not(any(windows, target_os = "macos")))]
struct ClockHold {
    rate: u32,
    target: String,
    child: Process,
}

#[cfg(not(any(windows, target_os = "macos")))]
impl ClockHold {
    fn prepare(hold: &mut Option<Self>, rate: u32, target: &str) -> Result<()> {
        if let Some(current) = hold
            && current.rate == rate
            && current.target == target
            && current.child.0.try_wait()?.is_none()
        {
            return Ok(());
        }
        *hold = None;
        let child = audio::keep_output_open(rate, (!target.is_empty()).then_some(target))?;
        *hold = Some(Self {
            rate,
            target: target.to_owned(),
            child,
        });
        Ok(())
    }
}

struct Active {
    child: Child,
    #[cfg(not(any(windows, target_os = "macos")))]
    target: String,
    #[cfg(windows)]
    _job: Job,
    events: Receiver<(Event, Instant)>,
    diagnostic: Option<String>,
    status: Option<ExitStatus>,
    ready: bool,
    generation: u64,
    upcoming: Option<TrackSource>,
    joined: Option<TrackSource>,
    origin: f64,
}

enum Event {
    Stdout(String),
    Stderr(String),
}

impl Playback {
    pub fn new(ctx: &Context) -> Self {
        Self {
            ctx: ctx.clone(),
            active: None,
            #[cfg(not(any(windows, target_os = "macos")))]
            clock_hold: None,
            duration: 0.0,
            technical: None,
            paused: false,
            meters: VuMeters::default(),
            offset: 0.0,
            clock: None,
        }
    }

    pub fn start(
        &mut self,
        track: &Track,
        server: Option<&Server>,
        settings: &Settings,
        position: f64,
        wake: &Sender<Message>,
    ) -> Result<()> {
        if let Some(active) = &mut self.active
            && active.joined.take().as_ref() == Some(&track.source)
            && position == 0.
        {
            self.duration = track.duration;
            self.technical = None;
            self.offset = 0.;
            self.clock = Some((0., Instant::now()));
            return Ok(());
        }
        self.stop_child();
        self.paused = false;
        self.duration = track.duration;
        self.technical = None;
        self.offset = position;

        // Keep using this executable if a rebuild replaces its on-disk path.
        #[cfg(not(any(windows, target_os = "macos")))]
        let mut command = Command::new("/proc/self/exe");
        #[cfg(any(windows, target_os = "macos"))]
        let mut command = Command::new(std::env::current_exe()?);
        match &track.source {
            TrackSource::Remote(source, id) => {
                command
                    .args(["remote", source, id])
                    .env_remove("EMBY_TOKEN");
            }
            TrackSource::File(path) => {
                command.arg("file").arg(path).env_remove("EMBY_TOKEN");
            }
            TrackSource::Emby(id) => {
                let server = server.ok_or(tr("Connecter le lecteur à Emby."))?;
                command
                    .args(["emby", id])
                    .env("EMBY_URL", &server.emby.base)
                    .env("EMBY_TOKEN", &server.emby.token);
            }
        }
        command.env("RUMBY_EFFECTS", serde_json::to_string(&settings.effects)?);
        match settings.rate {
            OutputRate::Fixed(rate) => {
                command.args(["--rate", &rate.to_string()]);
            }
            #[cfg(windows)]
            OutputRate::Automatic(_) => {
                command.arg("--device-max");
            }
            OutputRate::Source => {}
        }
        if !settings.target.is_empty() {
            command.args(["--target", &settings.target]);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        if settings.shared {
            command.arg("--shared");
        }
        if self.offset > 0.0 {
            command.args(["--start", &format!("{:.6}", self.offset)]);
        }
        command
            .args(["--events", "--meter"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(not(windows))]
        command
            .arg("--wait-output")
            .env("RUMBY_GUI_PLAYER", "1")
            .process_group(0)
            .stdin(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            command
                .args(["--backend", settings.backend.argument(), "--wait-output"])
                .stdin(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        #[cfg(windows)]
        let job = Job::attach(&mut child)?;
        let (send, events) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        self.active = Some(Active {
            child,
            #[cfg(not(any(windows, target_os = "macos")))]
            target: settings.target.clone(),
            #[cfg(windows)]
            _job: job,
            events,
            diagnostic: None,
            status: None,
            ready: cfg!(windows),
            generation: 0,
            upcoming: None,
            joined: None,
            origin: position,
        });
        read_events(
            stdout,
            send.clone(),
            wake.clone(),
            Event::Stdout,
            Some((self.meters.start(), self.ctx.clone())),
        )?;
        read_events(stderr, send, wake.clone(), Event::Stderr, None)?;
        let _ = wake.send(Message::PlaybackChanged);
        Ok(())
    }

    pub fn preload(&mut self, track: Option<&Track>) {
        let Some(active) = &mut self.active else {
            return;
        };
        if !active.ready || active.joined.is_some() {
            return;
        }
        let source = track.map(|t| &t.source);
        if active.upcoming.as_ref() == source {
            return;
        }
        active.generation += 1;
        active.upcoming = source.cloned();
        if let Some(stdin) = active.child.stdin.as_mut()
            && let Ok(line) = serde_json::to_string(&(active.generation, source))
        {
            let _ = writeln!(stdin, "{line}");
        }
    }

    pub fn discard_unclaimed_join(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.joined.is_some())
        {
            self.stop()
        }
    }

    pub fn poll(&mut self) -> Option<Result<()>> {
        let active = self.active.as_mut()?;
        let disconnected = loop {
            match active.events.try_recv() {
                Ok((Event::Stdout(line), received_at)) => {
                    let words: Vec<_> = line.split_whitespace().collect();
                    match words.as_slice() {
                        ["@join", generation, seconds] => {
                            if generation.parse::<u64>().ok() != Some(active.generation)
                                || active.upcoming.is_none()
                            {
                                self.stop_child();
                            } else {
                                active.joined = active.upcoming.take();
                                active.origin = -seconds.parse::<f64>().unwrap_or_default();
                            }
                            return Some(Ok(()));
                        }
                        ["@source", _, _, _, _, duration] => {
                            if let Ok(duration) = duration.parse::<f64>()
                                && duration.is_finite()
                                && duration > 0.0
                            {
                                self.duration = duration;
                            }
                        }
                        [
                            "@technical",
                            codec,
                            rate,
                            channels,
                            bits,
                            bitrate,
                            bpm,
                            container,
                        ] => {
                            self.technical = Some(Technical {
                                codec: (*codec).to_string(),
                                rate: rate.parse().unwrap_or_default(),
                                channels: channels.parse().unwrap_or_default(),
                                bits: bits.parse().unwrap_or_default(),
                                bitrate: bitrate.parse().unwrap_or_default(),
                                bpm: bpm.parse().unwrap_or_default(),
                                container: (*container).to_string(),
                            });
                        }
                        #[cfg(not(windows))]
                        ["@output", _rate, _, _] => {
                            if let Some(ready) = active.child.stdin.as_mut() {
                                let prepare = (|| -> Result<()> {
                                    #[cfg(not(target_os = "macos"))]
                                    ClockHold::prepare(
                                        &mut self.clock_hold,
                                        _rate.parse()?,
                                        &active.target,
                                    )?;
                                    ready.write_all(b"\n")?;
                                    active.ready = true;
                                    Ok(())
                                })();
                                if let Err(error) = prepare {
                                    return Some(Err(error));
                                }
                            }
                        }
                        ["@clock", rate, ticks] => {
                            if let (Ok(rate), Ok(ticks)) =
                                (rate.parse::<u32>(), ticks.parse::<u64>())
                                && rate > 0
                            {
                                self.clock = Some((
                                    (active.origin + ticks as f64 / f64::from(rate)).max(0.),
                                    received_at,
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                Ok((Event::Stderr(line), _)) => {
                    let line = line.trim();
                    if !line.is_empty() {
                        let diagnostic = active.diagnostic.get_or_insert_with(String::new);
                        if diagnostic.len() < 4096 {
                            if !diagnostic.is_empty() {
                                diagnostic.push('\n');
                            }
                            diagnostic.push_str(line);
                        }
                    }
                }
                Err(err) => break err == TryRecvError::Disconnected,
            }
        };
        if active.status.is_none() {
            match active.child.try_wait() {
                Ok(status) => active.status = status,
                Err(err) => return Some(Err(err.into())),
            }
        }
        if !disconnected {
            return None;
        }
        let status = active.status?;
        let active = self.active.take().unwrap();
        self.clock = None;
        self.meters.stop();
        if status.success() {
            self.offset = self.duration;
            Some(Ok(()))
        } else {
            Some(Err(active
                .diagnostic
                .unwrap_or_else(|| msg!("Lecture interrompue ({status}).", [status]))
                .into()))
        }
    }

    pub fn running(&self) -> bool {
        self.active.is_some()
    }
    pub fn playing(&self) -> bool {
        self.clock.is_some()
    }

    pub fn position(&self) -> f64 {
        let seconds = self.clock.map_or(self.offset, |(position, time)| {
            position + time.elapsed().as_secs_f64()
        });
        if self.duration > 0.0 {
            seconds.min(self.duration)
        } else {
            seconds
        }
    }

    pub fn pause_at(&mut self, seconds: f64) {
        self.stop_child();
        self.offset = seconds;
        self.paused = true;
    }

    pub fn release_clock(&mut self) {
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            self.clock_hold = None;
        }
    }

    pub fn stop(&mut self) {
        self.stop_child();
        self.release_clock();
        self.offset = 0.0;
        self.paused = false;
    }

    fn stop_child(&mut self) {
        self.clock = None;
        self.meters.stop();
        if let Some(mut active) = self.active.take()
            && active.status.is_none()
        {
            // The owned player starts in its own group. The decoder and PipeWire client inherit it.
            #[cfg(not(windows))]
            unsafe {
                libc::kill(-(active.child.id() as libc::pid_t), libc::SIGKILL);
            }
            #[cfg(windows)]
            active._job.terminate();
            let _ = active.child.wait();
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop_child();
    }
}

fn read_events(
    input: impl Read + Send + 'static,
    send: Sender<(Event, Instant)>,
    wake: Sender<Message>,
    event: fn(String) -> Event,
    meter: Option<(MeterFeed, Context)>,
) -> std::io::Result<()> {
    thread::Builder::new().spawn(move || {
        let mut rhythm = Rhythm::default();
        for line in BufReader::new(input).lines().map_while(|line| line.ok()) {
            if let Some((feed, ctx)) = &meter
                && let Some(levels) = line.strip_prefix("@levels ")
            {
                let mut fields = levels.split_whitespace();
                let mut number = || fields.next()?.parse::<f32>().ok().filter(|x| x.is_finite());
                if let (Some(left), Some(right)) = (number(), number()) {
                    let bass = number().unwrap_or_default().clamp(0.0, 1.0);
                    let treble = number().unwrap_or_default().clamp(0.0, 1.0);
                    let mut lights = rhythm.update(bass, treble);
                    let [bl, tl, br, tr] = [number(), number(), number(), number()];
                    // A soft knee keeps loud passages responsive. Older workers
                    // only supply the two combined bands.
                    let level = |value: f32, knee: f32| value.max(0.) / (value.max(0.) + knee);
                    lights.bass = [bl, br].map(|v| level(v.unwrap_or(bass), 0.065));
                    lights.treble = [tl, tr].map(|v| level(v.unwrap_or(treble), 0.021));
                    for (i, band) in lights.spectrum.iter_mut().enumerate() {
                        // Compensate for the lower energy of upper octaves.
                        let rms = number().unwrap_or_default();
                        let db = 20. * rms.max(1e-6).log10() + 0.8 * i as f32;
                        *band = ((db + 54.) / 42.).clamp(0., 1.);
                    }
                    if feed.report_audio([left, right], lights, Instant::now()) {
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                }
                continue;
            }
            let output_ready = line.starts_with("@output ") || line.starts_with("@join ");
            if send.send((event(line), Instant::now())).is_err() {
                return;
            }
            if output_ready {
                let _ = wake.send(Message::PlaybackChanged);
            }
        }
        drop(send);
        let _ = wake.send(Message::PlaybackChanged);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, time::Duration};

    #[test]
    fn level_events_wake_the_window_and_reach_it_without_polling_playback() {
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |_| {});
        let _ = ctx.run_ui(Default::default(), |_| {});
        let (repaint, repaints) = mpsc::channel();
        ctx.set_request_repaint_callback(move |info| {
            let _ = repaint.send(info);
        });
        let mut meters = VuMeters::default();
        let feed = meters.start();
        let (send, events) = mpsc::channel();
        let (wake, messages) = mpsc::channel();
        read_events(
            Cursor::new(
                b"@levels -8 -24 0.1 0.04 0.14 0 0 0.056 0 0.1 0.001\n@levels NaN 0\n@clock 48000 960\n",
            ),
            send,
            wake,
            Event::Stdout,
            Some((feed, ctx.clone())),
        )
        .unwrap();

        let repaint = repaints.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(repaint.viewport_id, ViewportId::ROOT);
        assert_eq!(repaint.delay, Duration::ZERO);
        let (event, _) = events.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(event, Event::Stdout(line) if line == "@clock 48000 960"));
        assert!(matches!(
            messages.recv_timeout(Duration::from_secs(2)),
            Ok(Message::PlaybackChanged)
        ));
        assert!(matches!(events.try_recv(), Err(TryRecvError::Disconnected)));
        assert!(matches!(
            messages.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = ctx.run_ui(Default::default(), |ui| meters.show(ui));
        assert_eq!(meters.levels(), [0.8, 0.4]);
        assert!(meters.lights.bass[0] > 0.6 && meters.lights.treble[1] > 0.6);
        assert_eq!([meters.lights.bass[1], meters.lights.treble[0]], [0.; 2]);
        assert_eq!(meters.lights.spectrum[0], 0.);
        assert!(meters.lights.spectrum[1] > 0.8);
        assert_eq!(meters.lights.spectrum[2], 0.);
        assert!(meters.lights.sparkle > 0.0 && meters.lights.pulse > 0.0);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Deserialize)]
struct PipeWireObject {
    info: Option<PipeWireInfo>,
}
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Deserialize)]
struct PipeWireInfo {
    props: Option<PipeWireProperties>,
}
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Deserialize)]
struct PipeWireProperties {
    #[serde(rename = "media.class")]
    class: Option<String>,
    #[serde(rename = "node.name")]
    name: Option<String>,
    #[serde(rename = "node.description")]
    description: Option<String>,
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn outputs() -> Result<Vec<(String, String)>> {
    let output = Command::new("timeout")
        .args(["4", "pw-dump"])
        .env_remove("EMBY_TOKEN")
        .output()?;
    if !output.status.success() {
        return Err("Impossible d’interroger les sorties PipeWire.".into());
    }
    let objects: Vec<PipeWireObject> = serde_json::from_slice(&output.stdout)?;
    let mut sinks: Vec<_> = objects
        .into_iter()
        .filter_map(|object| {
            let props = object.info?.props?;
            if props.class.as_deref() != Some("Audio/Sink") {
                return None;
            }
            let name = props.name?;
            Some((name.clone(), props.description.unwrap_or(name)))
        })
        .collect();
    sinks.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(sinks)
}

#[cfg(target_os = "macos")]
pub use crate::audio::macos::outputs;

#[cfg(windows)]
pub(super) struct Job(pub(super) std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Job {
    pub(super) fn new() -> std::io::Result<Self> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = Self(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(raw) });
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }

    fn attach(child: &mut Child) -> Result<Self> {
        use std::{io::Write, os::windows::io::AsRawHandle};
        use windows_sys::Win32::System::JobObjects::*;
        let result = (|| -> Result<Self> {
            let job = Self::new()?;
            if unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), child.as_raw_handle()) }
                == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            child
                .stdin
                .as_mut()
                .ok_or("Canal du lecteur Windows indisponible.")?
                .write_all(b"\n")?;
            Ok(job)
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }

    fn terminate(&self) {
        use std::os::windows::io::AsRawHandle;
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0.as_raw_handle(), 1);
        }
    }
}
