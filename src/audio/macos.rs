// Core Audio owns the buffers until the queue callback returns them. Decoding,
// metering and all blocking work stay on the producer thread.
use super::{AudioFormat, MediaInput, Options, OutputFormat, Result, meter, sequence::Sequence};
use objc2_audio_toolbox::*;
use objc2_core_audio_types::{
    AudioStreamBasicDescription, kAudioFormatFlagIsPacked, kAudioFormatFlagIsSignedInteger,
    kAudioFormatLinearPCM,
};
use objc2_core_foundation::CFString;
use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::ptr::{self, NonNull};
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

const BUFFERS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(10);

fn check(status: i32) -> Result<()> {
    if status != 0 {
        return Err(format!("Core Audio · OSStatus {status}").into());
    }
    Ok(())
}

unsafe extern "C-unwind" fn returned(
    context: *mut c_void,
    _: AudioQueueRef,
    buffer: AudioQueueBufferRef,
) {
    // The sender outlives synchronous disposal of the queue.
    let sender = unsafe { &*context.cast::<SyncSender<usize>>() };
    let _ = sender.try_send(buffer as usize);
}

struct Queue(AudioQueueRef);
impl Drop for Queue {
    fn drop(&mut self) {
        unsafe {
            AudioQueueDispose(self.0, true);
        }
    }
}

impl Queue {
    fn drain(&self) -> Result<()> {
        // A returned buffer may still be audible. Wait for the output itself.
        unsafe {
            check(AudioQueueStop(self.0, false))?;
        }
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let mut running = 0u32;
            let mut size = size_of::<u32>() as u32;
            unsafe {
                check(AudioQueueGetProperty(
                    self.0,
                    kAudioQueueProperty_IsRunning,
                    NonNull::from(&mut running).cast(),
                    NonNull::from(&mut size),
                ))?;
            }
            if running == 0 {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("Core Audio · délai de lecture dépassé".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

pub fn play(
    input: &MediaInput,
    source: &AudioFormat,
    output: OutputFormat,
    options: &Options,
) -> Result<()> {
    let mut pcm = Sequence::open(input, source, &output, options)?;
    let rate = output.rate;
    let frame = u32::from(source.channels) * u32::from(output.bits() / 8);
    let capacity = (rate / 50)
        .max(1)
        .checked_mul(frame)
        .ok_or("Format PCM invalide")?;
    let mut format = AudioStreamBasicDescription {
        mSampleRate: f64::from(rate),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsPacked | kAudioFormatFlagIsSignedInteger,
        mBytesPerPacket: frame,
        mFramesPerPacket: 1,
        mBytesPerFrame: frame,
        mChannelsPerFrame: source.channels.into(),
        mBitsPerChannel: output.bits().into(),
        mReserved: 0,
    };
    let (free, available) = mpsc::sync_channel::<usize>(BUFFERS);
    let mut raw = ptr::null_mut();
    unsafe {
        check(AudioQueueNewOutput(
            NonNull::from(&mut format),
            Some(returned),
            ptr::from_ref(&free).cast_mut().cast(),
            None,
            None,
            0,
            NonNull::from(&mut raw),
        ))?;
    }
    let queue = Queue(raw);
    if let Some(uid) = &options.target {
        let name = CFString::from_str(uid);
        let mut reference = ptr::from_ref(&*name);
        unsafe {
            check(AudioQueueSetProperty(
                queue.0,
                kAudioQueueProperty_CurrentDevice,
                NonNull::from(&mut reference).cast(),
                size_of_val(&reference) as u32,
            ))?;
        }
    }
    for _ in 0..BUFFERS {
        let mut buffer = ptr::null_mut();
        unsafe {
            check(AudioQueueAllocateBuffer(
                queue.0,
                capacity,
                NonNull::from(&mut buffer),
            ))?;
        }
        free.send(buffer as usize)?;
    }
    let mut meter = meter::MeteredSink::new(
        io::sink(),
        rate,
        source.channels,
        output.bits() / 8,
        meter::levels,
    );
    let mut data = vec![0u8; capacity as usize];
    let mut submitted = 0u64;
    let mut started = false;
    loop {
        let mut bytes = 0;
        while bytes < data.len() {
            let n = pcm.read(&mut data[bytes..])?;
            if n == 0 {
                break;
            }
            bytes += n;
        }
        if bytes == 0 {
            break;
        }
        if bytes % frame as usize != 0 {
            return Err("Trame PCM incomplète".into());
        }
        let buffer = available.recv_timeout(TIMEOUT)? as AudioQueueBufferRef;
        // The channel holds each allocated buffer exactly once until enqueue.
        unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(), (*buffer).mAudioData.as_ptr().cast(), bytes);
            (*buffer).mAudioDataByteSize = bytes as u32;
            check(AudioQueueEnqueueBuffer(queue.0, buffer, 0, ptr::null()))?;
        }
        if options.meter {
            meter.write_all(&data[..bytes])?;
        }
        submitted += bytes as u64 / u64::from(frame);
        let buffered = u64::from(capacity / frame) * BUFFERS as u64;
        if !started && submitted >= buffered {
            unsafe {
                check(AudioQueueStart(queue.0, ptr::null()))?;
            }
            started = true;
        }
        if started && options.events {
            println!("@clock {rate} {}", submitted.saturating_sub(buffered));
        }
    }
    if !started && submitted > 0 {
        unsafe {
            check(AudioQueueStart(queue.0, ptr::null()))?;
        }
    }
    if submitted > 0 {
        queue.drain()?;
    }
    Ok(())
}

#[cfg(feature = "desktop")]
pub fn outputs() -> Result<Vec<(String, String)>> {
    use objc2_core_audio::*;
    use objc2_core_foundation::CFRetained;

    fn property(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress {
            mSelector: selector,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain,
        }
    }

    fn size(id: AudioObjectID, address: &mut AudioObjectPropertyAddress) -> Result<u32> {
        let mut bytes = 0;
        unsafe {
            check(AudioObjectGetPropertyDataSize(
                id,
                address.into(),
                0,
                ptr::null(),
                (&mut bytes).into(),
            ))?;
        }
        Ok(bytes)
    }

    // The device UID and name properties each return an owned CFString.
    fn string(id: AudioObjectID, selector: u32) -> Result<String> {
        let mut address = property(selector, kAudioObjectPropertyScopeGlobal);
        let mut value = ptr::null_mut::<CFString>();
        let mut bytes = size_of_val(&value) as u32;
        unsafe {
            check(AudioObjectGetPropertyData(
                id,
                (&mut address).into(),
                0,
                ptr::null(),
                (&mut bytes).into(),
                NonNull::from(&mut value).cast(),
            ))?;
            let text = CFRetained::from_raw(NonNull::new(value).ok_or("Core Audio · CFString")?);
            Ok(text.to_string())
        }
    }

    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut list = property(
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
    );
    let mut bytes = size(system, &mut list)?;
    let stride = size_of::<AudioObjectID>();
    if bytes == 0 {
        return Ok(Vec::new());
    }
    let mut ids = vec![0u32; (bytes as usize).div_ceil(stride)];
    unsafe {
        check(AudioObjectGetPropertyData(
            system,
            (&mut list).into(),
            0,
            ptr::null(),
            (&mut bytes).into(),
            NonNull::from(&mut ids[0]).cast(),
        ))?;
    }
    let mut outputs = Vec::new();
    for id in ids.into_iter().take(bytes as usize / stride) {
        let mut streams = property(kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput);
        if size(id, &mut streams).unwrap_or_default() > 0
            && let (Ok(uid), Ok(name)) = (
                string(id, kAudioDevicePropertyDeviceUID),
                string(id, kAudioObjectPropertyName),
            )
        {
            outputs.push((uid, name));
        }
    }
    outputs.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(outputs)
}
