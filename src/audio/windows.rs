mod asio;

use std::io::{self, BufReader, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use wasapi::{
    AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
};

use super::{
    AudioFormat, Options, OutputFormat, check_decoded_duration, decoder, meter,
    quantize::Quantizer, rates::highest_supported_rate,
};
use crate::{Process, Result, media::MediaInput};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "desktop", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "desktop", serde(rename_all = "snake_case"))]
pub enum Backend {
    #[default]
    Wasapi,
    WasapiExclusive,
    Asio,
}

impl Backend {
    #[cfg(feature = "desktop")]
    pub const ALL: [Self; 3] = [Self::Wasapi, Self::WasapiExclusive, Self::Asio];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wasapi => "WASAPI partagé",
            Self::WasapiExclusive => "WASAPI exclusif",
            Self::Asio => "ASIO",
        }
    }

    #[cfg(feature = "desktop")]
    pub fn argument(self) -> &'static str {
        match self {
            Self::Wasapi => "wasapi",
            Self::WasapiExclusive => "wasapi-exclusive",
            Self::Asio => "asio",
        }
    }
}

impl std::str::FromStr for Backend {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value {
            "wasapi" => Ok(Self::Wasapi),
            "wasapi-exclusive" => Ok(Self::WasapiExclusive),
            "asio" => Ok(Self::Asio),
            _ => Err("Mode audio inconnu. Choisir wasapi, wasapi-exclusive ou asio."),
        }
    }
}

struct Com;

impl Com {
    fn new(sta: bool) -> Result<Self> {
        if sta {
            wasapi::initialize_sta()
        } else {
            wasapi::initialize_mta()
        }
        .ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        wasapi::deinitialize();
    }
}

pub(crate) struct PlaybackDevice {
    output: DeviceOutput,
    _com: Com,
}

enum DeviceOutput {
    Wasapi { device: Device, client: AudioClient },
    Asio(asio::Driver),
}

impl PlaybackDevice {
    pub fn open(options: &Options) -> Result<Self> {
        let com = Com::new(options.backend == Backend::Asio)?;
        let output = if options.backend == Backend::Asio {
            DeviceOutput::Asio(asio::Driver::open_selected(options.target.as_deref())?)
        } else {
            let enumerator = DeviceEnumerator::new()?;
            let device = match options.target.as_deref() {
                Some(id) => enumerator.get_device(id)?,
                None => enumerator.get_default_device(Direction::Render)?,
            };
            let client = device.get_iaudioclient()?;
            DeviceOutput::Wasapi { device, client }
        };
        Ok(Self { output, _com: com })
    }

    pub fn maximum_rate(&self, source: &AudioFormat, backend: Backend) -> Result<u32> {
        match &self.output {
            DeviceOutput::Asio(driver) => driver.maximum_rate(source.rate),
            DeviceOutput::Wasapi { client, .. } if backend == Backend::Wasapi => {
                Ok(client.get_mixformat()?.get_samplespersec())
            }
            DeviceOutput::Wasapi { device, client } => {
                let ranges = device.get_data_ranges().unwrap_or_default();
                let extra = ranges
                    .into_iter()
                    .map(|range| range.max_samplerate)
                    .chain(
                        client
                            .get_mixformat()
                            .ok()
                            .map(|mix| mix.get_samplespersec()),
                    )
                    .chain([source.rate]);
                highest_supported_rate(extra, |rate| {
                    exclusive_format(client, rate, source.channels, 16).is_some()
                })
                .ok_or_else(|| {
                    format!(
                        "WASAPI exclusif : aucun format PCM accepté pour {} canal(aux).",
                        source.channels
                    )
                    .into()
                })
            }
        }
    }
}

fn exclusive_format(
    client: &AudioClient,
    rate: u32,
    channels: u8,
    min_bits: usize,
) -> Option<WaveFormat> {
    let channel_counts = [Some(channels), (channels == 1).then_some(2)];
    [
        (32, 32, SampleType::Int),
        (32, 24, SampleType::Int),
        (24, 24, SampleType::Int),
        (32, 32, SampleType::Float),
        (16, 16, SampleType::Int),
    ]
    .into_iter()
    .find_map(|(container, valid, sample_type)| {
        let precision = if sample_type == SampleType::Float {
            24
        } else {
            valid
        };
        if precision < min_bits {
            return None;
        }
        channel_counts.into_iter().flatten().find_map(|channels| {
            let wave = WaveFormat::new(
                container,
                valid,
                sample_type,
                rate as usize,
                channels.into(),
                None,
            );
            client.is_supported_exclusive_with_quirks(&wave).ok()
        })
    })
}

#[cfg(feature = "desktop")]
pub fn outputs(backend: Backend) -> Result<Vec<(String, String)>> {
    if backend == Backend::Asio {
        let drivers = asio::drivers()?;
        if drivers.is_empty() {
            return Err("Aucun pilote ASIO 64 bits enregistré dans Windows.".into());
        }
        return Ok(drivers);
    }
    let _com = Com::new(false)?;
    let devices = DeviceEnumerator::new()?.get_device_collection(Direction::Render)?;
    let mut names: Vec<_> = (&devices)
        .into_iter()
        .filter_map(|device| {
            let device = device.ok()?;
            Some((device.get_id().ok()?, device.get_friendlyname().ok()?))
        })
        .collect();
    names.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(names)
}

type Meter = meter::MeteredSink<io::Sink, fn([f64; 2])>;

struct Pcm {
    input: BufReader<std::process::ChildStdout>,
    width: usize,
    channels: usize,
    meter: Option<Meter>,
    bytes: Vec<u8>,
}

impl Pcm {
    fn read(&mut self, frames: usize, samples: &mut Vec<i32>) -> io::Result<usize> {
        let frame_bytes = self.width * self.channels;
        self.bytes.resize(frames * frame_bytes, 0);
        let mut filled = 0;
        while filled < self.bytes.len() {
            let received = self.input.read(&mut self.bytes[filled..])?;
            if received == 0 {
                break;
            }
            filled += received;
        }
        if filled % frame_bytes != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Trame PCM incomplète.",
            ));
        }
        let bytes = &self.bytes[..filled];
        if let Some(meter) = &mut self.meter {
            meter.write_all(bytes)?;
        }
        samples.clear();
        samples.extend(bytes.chunks_exact(self.width).map(|sample| {
            if self.width == 2 {
                i32::from(i16::from_le_bytes(sample.try_into().unwrap())) << 16
            } else {
                i32::from_le_bytes(sample.try_into().unwrap())
            }
        }));
        Ok(filled / frame_bytes)
    }
}

fn levels([left, right]: [f64; 2]) {
    println!("@levels {left:.2} {right:.2}");
}

pub fn play(
    input: &MediaInput,
    source: &AudioFormat,
    output: OutputFormat,
    options: &Options,
    device: Option<PlaybackDevice>,
) -> Result<()> {
    let PlaybackDevice {
        output: device,
        _com,
    } = match device {
        Some(device) => device,
        None => PlaybackDevice::open(options)?,
    };
    if options.backend == Backend::Asio
        && options.rate.is_none()
        && (source.bits > 32 || source.codec.starts_with("PCM_F"))
    {
        return Err(
            "Le bit-perfect ASIO exige une source décodable en PCM entier sur 32 bits au plus."
                .into(),
        );
    }
    let mut process = Process::start(&mut decoder(input, &output, options.start))?;
    let pcm = Pcm {
        input: BufReader::new(process.0.stdout.take().unwrap()),
        channels: source.channels.into(),
        width: (output.bits() / 8).into(),
        meter: options.meter.then(|| {
            meter::MeteredSink::new(
                io::sink(),
                output.rate,
                source.channels,
                output.bits() / 8,
                levels as fn([f64; 2]),
            )
        }),
        bytes: Vec::new(),
    };
    let frames = match device {
        DeviceOutput::Asio(driver) => asio::play(pcm, source, &output, options, driver)?,
        DeviceOutput::Wasapi { client, .. } => play_wasapi(pcm, source, &output, options, client)?,
    };
    process.wait("du décodage audio")?;
    check_decoded_duration(
        frames as f64 / f64::from(output.rate),
        source.duration - options.start,
    )
}

fn play_wasapi(
    mut pcm: Pcm,
    source: &AudioFormat,
    output: &OutputFormat,
    options: &Options,
    mut client: AudioClient,
) -> Result<u64> {
    let exclusive = options.backend == Backend::WasapiExclusive;
    let (period, minimum) = client.get_device_period()?;
    let (wave, timing) = if exclusive {
        let bits = match (options.rate, source.bits) {
            (Some(_), _) => 16,
            (None, 0) => 24,
            (None, bits) => usize::from(bits.min(32)),
        };
        let wave = exclusive_format(&client, output.rate, source.channels, bits)
            .ok_or_else(|| format!("WASAPI exclusif : la sortie refuse {} Hz, {} canal(aux), PCM {} bits. Choisis une fréquence prise en charge ou le mode partagé.", output.rate, source.channels, bits))?;
        (
            wave,
            StreamMode::PollingExclusive {
                buffer_duration_hns: 1_000_000.max(period * 2),
                period_hns: period.max(minimum),
            },
        )
    } else {
        (
            WaveFormat::new(
                32,
                32,
                SampleType::Int,
                output.rate as usize,
                source.channels.into(),
                None,
            ),
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 1_000_000,
            },
        )
    };
    client
        .initialize_client(&wave, Direction::Render, timing, None)
        .map_err(|error| {
            format!(
                "{} · ouverture de la sortie impossible · {error}",
                options.backend.label()
            )
        })?;
    let render = client.get_audiorenderclient()?;
    let capacity = client.get_buffer_size()?;
    let width = usize::from(wave.get_bitspersample() / 8);
    let float = wave.get_subformat()? == SampleType::Float;
    let copies = usize::from(wave.get_nchannels()) / usize::from(source.channels);
    let mut quantizer = Quantizer::new(output.precision(source), wave.get_validbitspersample());
    let mut samples = Vec::new();
    let mut converted = Vec::new();
    let mut submitted = 0u64;
    let mut start = true;
    let mut next_clock = Instant::now();
    let mut last_progress = next_clock;
    loop {
        let padding = if start {
            0
        } else {
            client.get_current_padding()?
        };
        let available = capacity.saturating_sub(padding);
        if available >= (capacity / 4).max(1) || (start && available > 0) {
            let got = pcm.read(available as usize, &mut samples)?;
            if got == 0 {
                break;
            }
            converted.clear();
            for &sample in &samples {
                let bytes = if float {
                    ((f64::from(sample) / 2_147_483_648.0) as f32).to_le_bytes()
                } else {
                    quantizer.sample(sample).to_le_bytes()
                };
                for _ in 0..copies {
                    converted.extend_from_slice(&bytes[4 - width..]);
                }
            }
            render.write_to_device(&converted, None)?;
            submitted += got as u64;
            last_progress = Instant::now();
            if start {
                client.start_stream()?;
                start = false;
            }
        }
        if options.events && Instant::now() >= next_clock {
            println!(
                "@clock {} {}",
                output.rate,
                submitted.saturating_sub(u64::from(client.get_current_padding()?))
            );
            next_clock = Instant::now() + Duration::from_millis(40);
        }
        if last_progress.elapsed() > Duration::from_secs(5) {
            return Err("La sortie WASAPI n’avance plus.".into());
        }
        thread::sleep(Duration::from_millis(4));
    }
    if !start {
        let deadline = Instant::now() + Duration::from_secs(3);
        while client.get_current_padding()? != 0 {
            if Instant::now() >= deadline {
                return Err("WASAPI n’a pas terminé la lecture.".into());
            }
            thread::sleep(Duration::from_millis(4));
        }
        client.stop_stream()?;
    }
    Ok(submitted)
}
