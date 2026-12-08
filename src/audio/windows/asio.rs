use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CLSIDFromString, CoCreateInstance};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetDesktopWindow, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};

use super::{AudioFormat, Options, OutputFormat, Pcm, Quantizer, Result};
use crate::audio::rates::highest_supported_rate;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub(super) fn drivers() -> Result<Vec<(String, String)>> {
    let mut handle = ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide("SOFTWARE\\ASIO").as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(Vec::new());
    }
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    let key = Key(handle);
    let mut result = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut count = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                name.as_mut_ptr(),
                &mut count,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32).into());
        }
        let name = String::from_utf16_lossy(&name[..count as usize]);
        let query = |value: &str| {
            let mut text = [0u16; 512];
            let mut length = std::mem::size_of_val(&text) as u32;
            let status = unsafe {
                RegGetValueW(
                    key.0,
                    wide(&name).as_ptr(),
                    wide(value).as_ptr(),
                    RRF_RT_REG_SZ,
                    ptr::null_mut(),
                    text.as_mut_ptr().cast(),
                    &mut length,
                )
            };
            (status == 0).then(|| {
                String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or_default())
            })
        };
        if let Some(id) = query("CLSID") {
            result.push((
                id,
                query("Description")
                    .filter(|s| !s.is_empty())
                    .unwrap_or(name),
            ));
        }
    }
    result.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(result)
}

type This = *mut c_void;
type Status = extern "system" fn(This) -> i32;

// IASIO is IUnknown followed by the driver methods. Windows x64 uses one ABI
// for COM and C++ instance methods. No SDK or vendor driver is bundled.
#[repr(C)]
struct Vtable {
    query_interface: usize,
    add_ref: usize,
    release: extern "system" fn(This) -> u32,
    init: extern "system" fn(This, *mut c_void) -> i32,
    driver_name: usize,
    driver_version: usize,
    error_message: usize,
    start: Status,
    stop: Status,
    channels: extern "system" fn(This, *mut i32, *mut i32) -> i32,
    latencies: extern "system" fn(This, *mut i32, *mut i32) -> i32,
    buffer_size: extern "system" fn(This, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
    can_sample_rate: extern "system" fn(This, f64) -> i32,
    sample_rate: extern "system" fn(This, *mut f64) -> i32,
    set_sample_rate: extern "system" fn(This, f64) -> i32,
    clock_sources: usize,
    set_clock_source: usize,
    sample_position: usize,
    channel_info: extern "system" fn(This, *mut ChannelInfo) -> i32,
    create_buffers: extern "system" fn(This, *mut BufferInfo, i32, i32, *const Callbacks) -> i32,
    dispose_buffers: Status,
    control_panel: usize,
    future: usize,
    output_ready: Status,
}

#[repr(C)]
#[derive(Default)]
struct ChannelInfo {
    channel: i32,
    is_input: i32,
    is_active: i32,
    group: i32,
    sample_type: i32,
    name: [u8; 32],
}

#[repr(C)]
struct BufferInfo {
    is_input: i32,
    channel: i32,
    buffers: [*mut u8; 2],
}

#[repr(C)]
struct Callbacks {
    buffer_switch: extern "C" fn(i32, i32),
    rate_change: extern "C" fn(f64),
    message: extern "C" fn(i32, i32, *mut c_void, *mut f64) -> i32,
    time_info: extern "C" fn(*mut c_void, i32, i32) -> *mut c_void,
}

static CALLBACKS: Callbacks = Callbacks {
    buffer_switch,
    rate_change,
    message,
    time_info,
};

pub(super) struct Driver(This);

impl Driver {
    pub(super) fn open_selected(target: Option<&str>) -> Result<Self> {
        let available = drivers()?;
        let (id, _) = match target {
            Some(id) => available.iter().find(|(registered, _)| registered == id),
            None => available.first(),
        }
        .ok_or("Aucun pilote ASIO 64 bits sélectionné ou installé.")?;
        Self::open(id)
    }

    fn open(id: &str) -> Result<Self> {
        let mut clsid = Default::default();
        let mut driver = ptr::null_mut();
        let parsed = unsafe { CLSIDFromString(wide(id).as_ptr(), &mut clsid) };
        if parsed < 0 {
            return Err(format!("Identifiant de pilote ASIO invalide ({parsed:#x}).").into());
        }
        let status = unsafe {
            CoCreateInstance(
                &clsid,
                ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &clsid,
                &mut driver,
            )
        };
        if status < 0 || driver.is_null() {
            return Err(format!("Impossible d’ouvrir le pilote ASIO ({status:#x}).").into());
        }
        let driver = Self(driver);
        if (driver.api().init)(driver.0, unsafe { GetDesktopWindow() }) == 0 {
            return Err("Le pilote ASIO a refusé l’initialisation.".into());
        }
        Ok(driver)
    }

    fn api(&self) -> &Vtable {
        // The first member of the COM object is a pointer to the IASIO vtable.
        unsafe { &**self.0.cast::<*const Vtable>() }
    }

    pub(super) fn maximum_rate(&self, source_rate: u32) -> Result<u32> {
        let api = self.api();
        let mut current = 0.0;
        if (api.sample_rate)(self.0, &mut current) != 0 {
            current = 0.0;
        }
        highest_supported_rate([source_rate, current as u32], |rate| {
            let rate = f64::from(rate);
            rate == current || (api.can_sample_rate)(self.0, rate) == 0
        })
        .ok_or_else(|| "ASIO : le pilote n’accepte aucune des fréquences testées.".into())
    }

    fn set_rate(&self, requested: u32) -> Result<()> {
        let rate = f64::from(requested);
        let mut actual = 0.0;
        let api = self.api();
        if (api.sample_rate)(self.0, &mut actual) == 0 && actual == rate {
            return Ok(());
        }
        if (api.can_sample_rate)(self.0, rate) != 0
            || (api.set_sample_rate)(self.0, rate) != 0
            || (api.sample_rate)(self.0, &mut actual) != 0
            || actual != rate
        {
            return Err(format!(
                "Le pilote ASIO refuse {requested} Hz. Choisis une fréquence qu’il prend en charge."
            )
            .into());
        }
        Ok(())
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        (self.api().release)(self.0);
    }
}

struct Stream<'a> {
    driver: &'a Driver,
    started: bool,
}

impl Drop for Stream<'_> {
    fn drop(&mut self) {
        let api = self.driver.api();
        if self.started {
            (api.stop)(self.driver.0);
        }
        (api.dispose_buffers)(self.driver.0);
        if let Ok(mut state) = CALLBACK.lock() {
            *state = None;
        }
    }
}

#[derive(Clone, Copy)]
struct SampleFormat {
    bytes: usize,
    bits: u8,
    big_endian: bool,
    float: bool,
}

impl SampleFormat {
    fn from_driver(code: i32) -> Option<Self> {
        let big_endian = code < 16;
        let basic = if big_endian { code } else { code - 16 };
        let (bytes, bits, float) = match basic {
            0 => (2, 16, false),
            1 => (3, 24, false),
            2 => (4, 32, false),
            3 => (4, 24, true),
            4 => (8, 32, true),
            8 => (4, 16, false),
            9 => (4, 18, false),
            10 => (4, 20, false),
            11 => (4, 24, false),
            _ => return None,
        };
        Some(Self {
            bytes,
            bits,
            big_endian,
            float,
        })
    }

    fn encode(self, sample: i32, output: &mut [u8]) {
        if self.float {
            let normalized = f64::from(sample) / 2_147_483_648.0;
            if self.bytes == 4 {
                output.copy_from_slice(&if self.big_endian {
                    (normalized as f32).to_be_bytes()
                } else {
                    (normalized as f32).to_le_bytes()
                });
            } else {
                output.copy_from_slice(&if self.big_endian {
                    normalized.to_be_bytes()
                } else {
                    normalized.to_le_bytes()
                });
            }
        } else {
            let packed = sample >> (32 - self.bits);
            if self.big_endian {
                output.copy_from_slice(&packed.to_be_bytes()[4 - self.bytes..]);
            } else {
                output.copy_from_slice(&packed.to_le_bytes()[..self.bytes]);
            }
        }
    }
}

struct Output {
    buffers: [usize; 2],
    format: SampleFormat,
    quantizer: Quantizer,
}

#[derive(Default)]
struct Progress {
    played: AtomicU64,
    callbacks: AtomicU64,
    finished: AtomicBool,
    changed: AtomicBool,
}

struct CallbackState {
    driver: usize,
    signal_ready: bool,
    frames: usize,
    rate: f64,
    outputs: Vec<Output>,
    receiver: mpsc::Receiver<Vec<i32>>,
    samples: Vec<i32>,
    played: u64,
    waiting: Option<usize>,
    latency: usize,
    progress: Arc<Progress>,
}

static CALLBACK: Mutex<Option<CallbackState>> = Mutex::new(None);

extern "C" fn buffer_switch(index: i32, _: i32) {
    if let Ok(index @ 0..=1) = usize::try_from(index)
        && let Ok(mut guard) = CALLBACK.try_lock()
        && let Some(state) = &mut *guard
    {
        let count = state.outputs.len();
        let got = state.samples.len() / count;
        for (channel, output) in state.outputs.iter_mut().enumerate() {
            // createBuffers keeps both planar buffers alive until stop and disposeBuffers.
            let plane = unsafe {
                std::slice::from_raw_parts_mut(
                    output.buffers[index] as *mut u8,
                    state.frames * output.format.bytes,
                )
            };
            for (frame, sample) in plane.chunks_exact_mut(output.format.bytes).enumerate() {
                let value = state
                    .samples
                    .get(frame * count + channel)
                    .map_or(0, |&value| output.quantizer.sample(value));
                output.format.encode(value, sample);
            }
        }
        if state.signal_ready {
            let this = state.driver as This;
            (unsafe { (&**this.cast::<*const Vtable>()).output_ready })(this);
        }
        state.played += got as u64;
        state.progress.played.store(state.played, Ordering::Release);
        state.progress.callbacks.fetch_add(1, Ordering::Relaxed);
        state.samples = match state.receiver.try_recv() {
            Ok(samples) => samples,
            Err(mpsc::TryRecvError::Empty) => Vec::new(),
            Err(mpsc::TryRecvError::Disconnected) => {
                let left = state
                    .waiting
                    .get_or_insert(state.latency + 2 * state.frames);
                *left = left.saturating_sub(state.frames);
                if *left == 0 {
                    state.progress.finished.store(true, Ordering::Release);
                }
                Vec::new()
            }
        };
    }
}

extern "C" fn rate_change(rate: f64) {
    if let Ok(guard) = CALLBACK.try_lock()
        && let Some(state) = &*guard
        && state.rate != rate
    {
        state.progress.changed.store(true, Ordering::Release);
    }
}

extern "C" fn message(selector: i32, value: i32, _: *mut c_void, _: *mut f64) -> i32 {
    match selector {
        1 => i32::from(matches!(value, 2 | 3 | 5)),
        2 => 2,
        3 | 5 => {
            if let Ok(guard) = CALLBACK.try_lock()
                && let Some(state) = &*guard
            {
                state.progress.changed.store(true, Ordering::Release);
            }
            1
        }
        _ => 0,
    }
}

extern "C" fn time_info(time: *mut c_void, index: i32, direct: i32) -> *mut c_void {
    buffer_switch(index, direct);
    time
}

fn check(status: i32, stage: &str) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("ASIO · {stage} ({status}).").into())
    }
}

pub(super) fn play(
    mut pcm: Pcm,
    source: &AudioFormat,
    output: &OutputFormat,
    options: &Options,
    driver: Driver,
) -> Result<u64> {
    let api = driver.api();
    driver.set_rate(output.rate)?;
    let (mut inputs, mut outputs) = (0, 0);
    check(
        (api.channels)(driver.0, &mut inputs, &mut outputs),
        "canaux indisponibles",
    )?;
    if outputs < source.channels.into() {
        return Err(format!(
            "Le pilote ASIO offre {outputs} sorties. Ce morceau en demande {}.",
            source.channels
        )
        .into());
    }

    let mut sizes = [0i32; 4];
    let [minimum, maximum, preferred, granularity] = &mut sizes;
    check(
        (api.buffer_size)(driver.0, minimum, maximum, preferred, granularity),
        "taille de tampon indisponible",
    )?;
    if *preferred < 1 || *preferred > 65_536 || *preferred < *minimum || *preferred > *maximum {
        return Err("Taille de tampon ASIO non prise en charge.".into());
    }
    let frames = *preferred as usize;
    let mut formats = Vec::new();
    let mut buffers = Vec::new();
    let required = if source.bits == 0 { 24 } else { source.bits };
    for channel in 0..i32::from(source.channels) {
        let mut info = ChannelInfo {
            channel,
            ..Default::default()
        };
        check(
            (api.channel_info)(driver.0, &mut info),
            "format d’un canal indisponible",
        )?;
        let format = SampleFormat::from_driver(info.sample_type).ok_or_else(|| {
            format!(
                "Format d’échantillon ASIO {} non pris en charge.",
                info.sample_type
            )
        })?;
        if options.rate.is_none() && format.bits < required {
            return Err(format!(
                "Le bit-perfect demande {required} bits. Le canal ASIO {} en accepte {}.",
                channel + 1,
                format.bits
            )
            .into());
        }
        formats.push(format);
        buffers.push(BufferInfo {
            is_input: 0,
            channel,
            buffers: [ptr::null_mut(); 2],
        });
    }

    check(
        (api.create_buffers)(
            driver.0,
            buffers.as_mut_ptr(),
            buffers.len() as i32,
            frames as i32,
            &CALLBACKS,
        ),
        "création des tampons impossible",
    )?;
    let mut stream = Stream {
        driver: &driver,
        started: false,
    };
    let outputs = buffers
        .iter()
        .zip(formats)
        .map(|(buffer, format)| {
            if buffer.buffers.iter().any(|p| p.is_null()) {
                return Err("Le pilote ASIO a renvoyé un canal sans tampon.");
            }
            Ok(Output {
                buffers: buffer.buffers.map(|p| p as usize),
                format,
                quantizer: Quantizer::new(
                    output.precision(source),
                    if format.float { 32 } else { format.bits.into() },
                ),
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let (mut input_latency, mut output_latency) = (0, 0);
    (api.latencies)(driver.0, &mut input_latency, &mut output_latency);
    let latency = output_latency.clamp(0, (output.rate * 3) as i32) as usize;
    let mut initial = Vec::new();
    if pcm.read(frames, &mut initial)? == 0 {
        return Ok(0);
    }
    let (send, receiver) = mpsc::sync_channel(12);
    let producer =
        thread::Builder::new()
            .name("rumby-asio-pcm".into())
            .spawn(move || -> io::Result<()> {
                loop {
                    let mut samples = Vec::new();
                    if pcm.read(frames, &mut samples)? == 0 || send.send(samples).is_err() {
                        return Ok(());
                    }
                }
            })?;
    let progress = Arc::new(Progress::default());
    *CALLBACK.lock().map_err(|_| "État ASIO indisponible.")? = Some(CallbackState {
        driver: driver.0 as usize,
        signal_ready: (api.output_ready)(driver.0) == 0,
        frames,
        rate: f64::from(output.rate),
        outputs,
        receiver,
        samples: initial,
        played: 0,
        waiting: None,
        latency,
        progress: progress.clone(),
    });

    check((api.start)(driver.0), "démarrage impossible")?;
    stream.started = true;
    let mut last_update = Instant::now();
    let mut previous_callback = 0;
    let mut next_clock = last_update;
    while !progress.finished.load(Ordering::Acquire) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if progress.changed.load(Ordering::Acquire) {
            return Err("Le pilote ASIO a changé de fréquence ou demandé une réinitialisation. Relance le morceau.".into());
        }
        let now = Instant::now();
        // A live driver can keep rendering silence while the decoder waits for Emby.
        let callbacks = progress.callbacks.load(Ordering::Relaxed);
        if previous_callback != callbacks {
            last_update = now;
            previous_callback = callbacks;
        }
        if options.events && now >= next_clock {
            println!(
                "@clock {} {}",
                output.rate,
                progress
                    .played
                    .load(Ordering::Acquire)
                    .saturating_sub(latency as u64)
            );
            next_clock = now + Duration::from_millis(40);
        }
        if last_update.elapsed() > Duration::from_secs(12) {
            return Err("Le pilote ASIO n’avance plus.".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    drop(stream);
    producer.join().map_err(|_| "Décodage ASIO interrompu.")??;
    Ok(progress.played.load(Ordering::Acquire))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_samples_are_preserved_across_driver_layouts() {
        let sample = -0x3456_7800i32;
        for (code, bytes) in [
            (1, vec![0xcb, 0xa9, 0x88]),
            (17, vec![0x88, 0xa9, 0xcb]),
            (27, vec![0x88, 0xa9, 0xcb, 0xff]),
            (18, sample.to_le_bytes().to_vec()),
        ] {
            let format = SampleFormat::from_driver(code).unwrap();
            let mut actual = vec![0; format.bytes];
            format.encode(sample, &mut actual);
            assert_eq!(actual, bytes);
        }
    }
}
