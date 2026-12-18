mod asio;

use std::io::{self, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use wasapi::{
    AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError,
    WaveFormat,
};
use windows_sys::Win32::Foundation::E_INVALIDARG;
use windows_sys::Win32::Media::Audio::{
    AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_UNSUPPORTED_FORMAT,
};

use super::{
    AudioFormat, Options, OutputFormat, check_decoded_duration, decoder, meter,
    quantize::Quantizer, rates::candidate_rates,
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
    Wasapi {
        client: AudioClient,
        wave: WaveFormat,
    },
    Asio(asio::Driver),
}

impl PlaybackDevice {
    pub fn open(options: &mut Options, source: &AudioFormat) -> Result<Self> {
        let com = Com::new(options.backend != Backend::Wasapi)?;
        let output = if options.backend == Backend::Asio {
            let driver = asio::Driver::open_selected(options.target.as_deref())?;
            if options.device_max {
                options.rate = Some(driver.maximum_rate(source.rate)?);
            }
            DeviceOutput::Asio(driver)
        } else {
            let enumerator = DeviceEnumerator::new()?;
            let device = match options.target.as_deref() {
                Some(id) => enumerator.get_device(id)?,
                None => enumerator.get_default_device(Direction::Render)?,
            };
            let mut client = device.get_iaudioclient()?;
            let (client, wave) = if options.backend == Backend::WasapiExclusive {
                open_exclusive(&device, client, options, source)?
            } else {
                if options.device_max {
                    options.rate = Some(client.get_mixformat()?.get_samplespersec());
                }
                let wave = WaveFormat::new(
                    32,
                    32,
                    SampleType::Int,
                    options.rate.unwrap_or(source.rate) as usize,
                    source.channels.into(),
                    None,
                );
                if !options.inspect {
                    client
                        .initialize_client(
                            &wave,
                            Direction::Render,
                            StreamMode::PollingShared {
                                autoconvert: true,
                                buffer_duration_hns: 1_000_000,
                            },
                            None,
                        )
                        .map_err(|error| wasapi_open_error(options.backend, &wave, error))?;
                }
                (client, wave)
            };
            DeviceOutput::Wasapi { client, wave }
        };
        Ok(Self { output, _com: com })
    }
}

fn open_exclusive(
    device: &Device,
    mut client: AudioClient,
    options: &mut Options,
    source: &AudioFormat,
) -> Result<(AudioClient, WaveFormat)> {
    let rates = if options.device_max {
        let ranges = device.get_data_ranges().unwrap_or_default();
        let mix_rate = client
            .get_mixformat()
            .ok()
            .map(|mix| mix.get_samplespersec());
        candidate_rates(
            ranges
                .into_iter()
                .map(|range| range.max_samplerate)
                .chain(mix_rate)
                .chain([source.rate]),
        )
    } else {
        vec![options.rate.unwrap_or(source.rate)]
    };
    let min_bits = if options.device_max || options.rate.is_some() {
        16
    } else if source.bits == 0 {
        24
    } else {
        usize::from(source.bits.min(32))
    };
    let mut first_refusal = None;
    for rate in rates {
        for candidate in exclusive_formats(rate, source.channels, min_bits) {
            let Ok(wave) = client.is_supported_exclusive_with_quirks(&candidate) else {
                continue;
            };
            if !options.inspect {
                let timing = StreamMode::PollingExclusive {
                    buffer_duration_hns: 1_000_000,
                    period_hns: 0, // Use the driver's default device period.
                };
                if let Err(error) = client.initialize_client(&wave, Direction::Render, timing, None)
                {
                    let format_refused = matches!(
                        &error,
                        WasapiError::Windows(error)
                            if matches!(error.code().0, AUDCLNT_E_UNSUPPORTED_FORMAT | E_INVALIDARG)
                    );
                    let message = wasapi_open_error(options.backend, &wave, error);
                    if !format_refused {
                        return Err(message.into());
                    }
                    first_refusal.get_or_insert(message);
                    // A client whose initialization failed may no longer be reusable.
                    drop(client);
                    client = device.get_iaudioclient()?;
                    continue;
                }
            }
            if options.device_max {
                options.rate = Some(rate);
            }
            return Ok((client, wave));
        }
    }
    Err(first_refusal
        .unwrap_or_else(|| {
            let frequency = if options.device_max {
                String::new()
            } else {
                format!(" à {} Hz", options.rate.unwrap_or(source.rate))
            };
            format!(
                "WASAPI exclusif · aucun format PCM d’au moins {min_bits} bits{frequency} accepté pour {} canal(aux).",
                source.channels,
            )
        })
        .into())
}

fn exclusive_formats(rate: u32, channels: u8, min_bits: usize) -> impl Iterator<Item = WaveFormat> {
    let channel_counts = [Some(channels), (channels == 1).then_some(2)];
    [
        (32, 32, SampleType::Int),
        (32, 24, SampleType::Int),
        (24, 24, SampleType::Int),
        (32, 32, SampleType::Float),
        (16, 16, SampleType::Int),
    ]
    .into_iter()
    .filter(move |&(_, valid, sample_type)| {
        let precision = if sample_type == SampleType::Float {
            24
        } else {
            valid
        };
        precision >= min_bits
    })
    .flat_map(move |(container, valid, sample_type)| {
        channel_counts.into_iter().flatten().map(move |channels| {
            WaveFormat::new(
                container,
                valid,
                sample_type,
                rate as usize,
                channels.into(),
                None,
            )
        })
    })
}

fn wasapi_open_error(backend: Backend, wave: &WaveFormat, error: WasapiError) -> String {
    let detail = match &error {
        WasapiError::Windows(error) if error.code().0 == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => {
            " · Le mode exclusif est désactivé pour ce périphérique dans les paramètres de son Windows."
        }
        WasapiError::Windows(error) if error.code().0 == AUDCLNT_E_DEVICE_IN_USE => {
            " · Le périphérique est déjà utilisé par une autre application."
        }
        _ => "",
    };
    format!(
        "{} · ouverture impossible à {} Hz, {} canal(aux), PCM {} bits · {error}{detail}",
        backend.label(),
        wave.get_samplespersec(),
        wave.get_nchannels(),
        wave.get_validbitspersample(),
    )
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
    input: super::buffer::BufferedPcm,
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
    device: PlaybackDevice,
) -> Result<()> {
    let PlaybackDevice {
        output: device,
        _com,
    } = device;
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
        input: super::buffer::BufferedPcm::new(
            process.0.stdout.take().unwrap(),
            output.rate,
            source.channels,
            output.bits() / 8,
        )?,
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
        DeviceOutput::Wasapi { client, wave } => {
            play_wasapi(pcm, source, &output, options, client, wave)?
        }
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
    client: AudioClient,
    wave: WaveFormat,
) -> Result<u64> {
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
