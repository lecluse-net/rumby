// Keep one device stream. Only join fully primed, format-compatible decoders.
use super::{AudioFormat, MediaInput, Options, OutputFormat, buffer::BufferedPcm, decoder};
use crate::{Process, Result};
use std::io::{self, Read};

pub(super) struct Sequence {
    current: Part,
    bytes: u64,
    elapsed: u64,
    finished: bool,
    bytes_per_second: u64,
    #[cfg(feature = "desktop")]
    next: Option<preload::Slot>,
}

struct Part {
    pcm: BufferedPcm,
    process: Process,
    remaining: f64,
    _relay: Option<MediaInput>,
}

impl Part {
    fn open(
        input: &MediaInput,
        source: &AudioFormat,
        output: &OutputFormat,
        start: f64,
    ) -> Result<Self> {
        let mut process = Process::start(&mut decoder(input, output, start, source.rate))?;
        let pcm = BufferedPcm::new(
            process.0.stdout.take().unwrap(),
            output.rate,
            source.channels,
            output.bits() / 8,
            input.is_remote(),
        )?;
        Ok(Self {
            pcm,
            process,
            remaining: source.duration - start,
            _relay: None,
        })
    }
}

impl Sequence {
    pub(super) fn open(
        input: &MediaInput,
        source: &AudioFormat,
        output: &OutputFormat,
        options: &Options,
    ) -> Result<Self> {
        Ok(Self {
            current: Part::open(input, source, output, options.start)?,
            bytes: 0,
            elapsed: 0,
            finished: false,
            bytes_per_second: u64::from(output.rate)
                * u64::from(source.channels)
                * u64::from(output.bits() / 8),
            #[cfg(feature = "desktop")]
            next: (options.wait_output && options.events)
                .then(|| preload::listen(source, output, options)),
        })
    }
}

impl Read for Sequence {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.finished || buf.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.current.pcm.read(buf)?;
            if n > 0 {
                self.bytes += n as u64;
                return Ok(n);
            }
            self.current
                .process
                .wait("du décodage audio")
                .and_then(|_| {
                    super::check_decoded_duration(
                        self.bytes as f64 / self.bytes_per_second as f64,
                        self.current.remaining,
                    )
                })
                .map_err(|e| io::Error::other(e.to_string()))?;
            self.elapsed += self.bytes;
            self.bytes = 0;
            #[cfg(feature = "desktop")]
            if let Some(slot) = &self.next
                && let Some((id, part, source)) = slot.lock().unwrap().take()
            {
                println!(
                    "@join {id} {:.9}",
                    self.elapsed as f64 / self.bytes_per_second as f64
                );
                source.report();
                self.current = part;
                continue;
            }
            self.finished = true;
            return Ok(0);
        }
    }
}

#[cfg(feature = "desktop")]
mod preload {
    use super::*;
    use crate::{desktop::TrackSource, source::Source};
    use std::{
        io::BufRead,
        sync::{Arc, Mutex},
        thread,
    };

    pub(super) type Slot = Arc<Mutex<Option<(u64, Part, AudioFormat)>>>;
    pub(super) fn listen(source: &AudioFormat, output: &OutputFormat, options: &Options) -> Slot {
        let slot = Slot::default();
        let ready = slot.clone();
        let format = (output.rate, output.bits(), source.channels);
        #[cfg(windows)]
        let precision = output.precision(source);
        let fixed = options.rate;
        // A single producer bounds memory and the number of decoder processes.
        let (send, recv) = std::sync::mpsc::channel();
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let latest = generation.clone();
        let clear = slot.clone();
        use std::sync::atomic::Ordering::SeqCst;
        thread::spawn(move || {
            for line in io::stdin().lock().lines().map_while(|r| r.ok()) {
                let Ok((id, next)) = serde_json::from_str::<(u64, Option<TrackSource>)>(&line)
                else {
                    continue;
                };
                latest.store(id, SeqCst);
                let old = clear.lock().unwrap().take();
                drop(old);
                if let Some(track) = next
                    && send.send((id, track)).is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for (id, track) in recv {
                if generation.load(SeqCst) != id {
                    continue;
                }
                let source = match track {
                    TrackSource::Emby(id) => Source::Emby(id),
                    TrackSource::Remote(key, id) => Source::Remote(key, id),
                    TrackSource::File(path) => Source::File(path),
                };
                let Ok(input) = MediaInput::open(&source) else {
                    continue;
                };
                let Ok(info) = AudioFormat::probe(&input) else {
                    continue;
                };
                let output = OutputFormat::new(&info, fixed);
                if (output.rate, output.bits(), info.channels) != format
                    || info.duration <= 0.
                    || generation.load(SeqCst) != id
                {
                    continue;
                }
                #[cfg(windows)]
                if output.precision(&info) != precision
                    || (fixed.is_none() && (info.bits > 32 || info.codec.starts_with("PCM_F")))
                {
                    continue;
                }
                if let Ok(mut part) = Part::open(&input, &info, &output, 0.) {
                    if part.pcm.is_empty() {
                        continue;
                    }
                    part._relay = Some(input);
                    let mut guard = ready.lock().unwrap();
                    if generation.load(SeqCst) == id {
                        *guard = Some((id, part, info))
                    }
                }
            }
        });
        slot
    }
}

#[cfg(all(test, feature = "desktop", unix))]
#[test]
fn joins_short_pcm_blocks_without_padding_or_dropping_frames() {
    let part = |sample| Part {
        pcm: BufferedPcm::new(io::Cursor::new(vec![sample; 206]), 100, 1, 2, false).unwrap(),
        process: Process::start(&mut std::process::Command::new("true")).unwrap(),
        remaining: 1.03,
        _relay: None,
    };
    let slot = preload::Slot::default();
    *slot.lock().unwrap() = Some((1, part(91), AudioFormat::default()));
    let mut stream = Sequence {
        current: part(45),
        bytes: 0,
        elapsed: 0,
        bytes_per_second: 200,
        next: Some(slot),
        finished: false,
    };
    let mut samples = Vec::new();
    stream.read_to_end(&mut samples).unwrap();
    assert_eq!(samples, [vec![45; 206], vec![91; 206]].concat());
    assert_eq!(stream.read(&mut [0]).unwrap(), 0);
}
