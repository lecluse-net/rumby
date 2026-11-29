#[cfg(not(windows))]
use std::io::Write;
use std::io::{BufRead, BufReader, Read};
#[cfg(not(windows))]
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Instant;

use eframe::egui::Context;
use serde::{Deserialize, Serialize};

use super::library::{Server, Track, TrackSource};
use super::meters::VuMeters;
use crate::Result;
#[cfg(windows)]
use crate::audio::windows::Backend;
#[cfg(not(windows))]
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
    pub target: String,
    pub shared: bool,
    #[cfg(windows)]
    pub backend: Backend,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            #[cfg(not(windows))]
            rate: OutputRate::Fixed(192_000),
            #[cfg(windows)]
            rate: OutputRate::DEVICE_MAX,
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

#[derive(Default)]
pub struct Playback {
    active: Option<Active>,
    #[cfg(not(windows))]
    clock_hold: Option<ClockHold>,
    pub duration: f64,
    pub technical: Option<Technical>,
    pub paused: bool,
    pub meters: VuMeters,
    offset: f64,
    clock: Option<(f64, Instant)>,
}

#[cfg(not(windows))]
struct ClockHold {
    rate: u32,
    target: String,
    child: Process,
}

#[cfg(not(windows))]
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
    #[cfg(not(windows))]
    target: String,
    #[cfg(windows)]
    _job: Job,
    events: Receiver<Event>,
    diagnostic: Option<String>,
    status: Option<ExitStatus>,
}

enum Event {
    Stdout(String),
    Stderr(String),
}

impl Playback {
    pub fn start(
        &mut self,
        track: &Track,
        server: Option<&Server>,
        settings: &Settings,
        position: f64,
        ctx: &Context,
    ) -> Result<()> {
        self.stop_child();
        self.paused = false;
        self.duration = track.duration;
        self.technical = None;
        self.offset = position;

        // Keep using this executable if a rebuild replaces its on-disk path.
        #[cfg(not(windows))]
        let mut command = Command::new("/proc/self/exe");
        #[cfg(windows)]
        let mut command = Command::new(std::env::current_exe()?);
        match &track.source {
            TrackSource::File(path) => {
                command.arg("file").arg(path).env_remove("EMBY_TOKEN");
            }
            TrackSource::Emby(id) => {
                let server = server.ok_or("Connecter le lecteur à Emby.")?;
                command
                    .args(["emby", id])
                    .env("EMBY_URL", &server.emby.base)
                    .env("EMBY_TOKEN", &server.emby.token);
            }
        }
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
        #[cfg(not(windows))]
        if settings.shared {
            command.arg("--shared");
        }
        if position > 0.0 {
            command.args(["--start", &format!("{position:.6}")]);
        }
        command
            .args(["--events", "--meter"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(not(windows))]
        command
            .arg("--wait-output")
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
            #[cfg(not(windows))]
            target: settings.target.clone(),
            #[cfg(windows)]
            _job: job,
            events,
            diagnostic: None,
            status: None,
        });
        read_events(stdout, send.clone(), ctx.clone(), Event::Stdout)?;
        read_events(stderr, send, ctx.clone(), Event::Stderr)?;
        Ok(())
    }

    pub fn poll(&mut self) -> Option<Result<()>> {
        let active = self.active.as_mut()?;
        let disconnected = loop {
            match active.events.try_recv() {
                Ok(Event::Stdout(line)) => {
                    let words: Vec<_> = line.split_whitespace().collect();
                    match words.as_slice() {
                        ["@source", _, _, _, _, duration] => {
                            if let Ok(duration) = duration.parse::<f64>()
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
                        ["@output", rate, _, _] => {
                            if let Some(mut ready) = active.child.stdin.take() {
                                let prepare = (|| -> Result<()> {
                                    ClockHold::prepare(
                                        &mut self.clock_hold,
                                        rate.parse()?,
                                        &active.target,
                                    )?;
                                    ready.write_all(b"\n")?;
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
                            {
                                self.clock = Some((
                                    self.offset + ticks as f64 / f64::from(rate),
                                    Instant::now(),
                                ));
                            }
                        }
                        ["@levels", left, right] => {
                            if let (Ok(left), Ok(right)) =
                                (left.parse::<f32>(), right.parse::<f32>())
                                && left.is_finite()
                                && right.is_finite()
                            {
                                self.meters.report([left, right]);
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::Stderr(line)) => {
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
                .unwrap_or_else(|| format!("Lecture interrompue ({status})."))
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
        #[cfg(not(windows))]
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
    send: mpsc::Sender<Event>,
    ctx: Context,
    event: fn(String) -> Event,
) -> std::io::Result<()> {
    thread::Builder::new().spawn(move || {
        for line in BufReader::new(input).lines().map_while(|line| line.ok()) {
            if send.send(event(line)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
        drop(send);
        ctx.request_repaint();
    })?;
    Ok(())
}

#[cfg(not(windows))]
#[derive(Deserialize)]
struct PipeWireObject {
    info: Option<PipeWireInfo>,
}
#[cfg(not(windows))]
#[derive(Deserialize)]
struct PipeWireInfo {
    props: Option<PipeWireProperties>,
}
#[cfg(not(windows))]
#[derive(Deserialize)]
struct PipeWireProperties {
    #[serde(rename = "media.class")]
    class: Option<String>,
    #[serde(rename = "node.name")]
    name: Option<String>,
    #[serde(rename = "node.description")]
    description: Option<String>,
}

#[cfg(not(windows))]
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

#[cfg(windows)]
struct Job(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Job {
    fn attach(child: &mut Child) -> Result<Self> {
        use std::{
            io::Write,
            os::windows::io::{AsRawHandle, FromRawHandle},
        };
        use windows_sys::Win32::System::JobObjects::*;
        let result = (|| -> Result<Self> {
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(std::io::Error::last_os_error().into());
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
                || unsafe { AssignProcessToJobObject(raw, child.as_raw_handle()) } == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            child
                .stdin
                .take()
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
