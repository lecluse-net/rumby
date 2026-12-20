use std::io::{self, Cursor, Read};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const BLOCKS_PER_SECOND: usize = 20;
const QUEUE_BLOCKS: usize = 10 * BLOCKS_PER_SECOND;
const MAX_QUEUE_BYTES: usize = 32 * 1024 * 1024;

pub(super) struct BufferedPcm {
    current: Cursor<Vec<u8>>,
    queue: Receiver<io::Result<Vec<u8>>>,
}

impl BufferedPcm {
    #[cfg(feature = "desktop")]
    pub(super) fn is_empty(&self) -> bool {
        self.current.get_ref().is_empty()
    }

    pub(super) fn new(
        mut decoded: impl Read + Send + 'static,
        rate: u32,
        channels: u8,
        sample_bytes: u8,
    ) -> io::Result<Self> {
        let frame = usize::from(channels) * usize::from(sample_bytes);
        let frames =
            (rate as usize / BLOCKS_PER_SECOND).clamp(1, MAX_QUEUE_BYTES / QUEUE_BLOCKS / frame);
        let block = frames * frame;

        // Prime before starting the device. Short tracks return as soon as FFmpeg closes.
        let initial = read_block(&mut decoded, block * (BLOCKS_PER_SECOND / 2))?;
        let (send, queue) = mpsc::sync_channel(QUEUE_BLOCKS);
        thread::Builder::new()
            .name("rumby-pcm-buffer".into())
            .spawn(move || {
                loop {
                    let next = read_block(&mut decoded, block);
                    let finished = !matches!(&next, Ok(bytes) if !bytes.is_empty());
                    if send.send(next).is_err() || finished {
                        break;
                    }
                }
            })?;
        Ok(Self {
            current: Cursor::new(initial),
            queue,
        })
    }
}

fn read_block(input: &mut impl Read, size: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size);
    input.take(size as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

impl Read for BufferedPcm {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.current.get_ref().is_empty() {
            return Ok(0);
        }
        if self.current.position() as usize == self.current.get_ref().len() {
            // An empty block marks EOF. A disconnected producer alone is an error.
            let next = self
                .queue
                .recv()
                .map_err(|_| io::Error::other("Remplissage du tampon audio interrompu."))??;
            self.current = Cursor::new(next);
        }
        self.current.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn preserves_short_tracks_and_partial_final_blocks() {
        for len in [0, 12, 200, 2012, 9000] {
            let bytes: Vec<_> = (0..len).map(|i| i as u8).collect();
            let mut pcm = BufferedPcm::new(Cursor::new(bytes.clone()), 100, 2, 2).unwrap();
            let mut played = Vec::new();
            io::copy(&mut pcm, &mut played).unwrap();
            assert_eq!(played, bytes);
            assert_eq!(pcm.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn queued_audio_is_available_while_decoder_is_stalled() {
        struct Stall(mpsc::Sender<()>, Receiver<()>);
        impl Read for Stall {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                self.0.send(()).unwrap();
                let _ = self.1.recv();
                Err(io::Error::other("decoder failed"))
            }
        }

        let (notify, stalled) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let input = io::repeat(42).take(400).chain(Stall(notify, wait));
        let mut pcm = BufferedPcm::new(input, 100, 2, 2).unwrap();
        stalled.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut audio = [0; 400];
        pcm.read_exact(&mut audio).unwrap();
        assert_eq!(audio, [42; 400]);
        resume.send(()).unwrap();
        assert_eq!(
            pcm.read(&mut [0]).unwrap_err().to_string(),
            "decoder failed"
        );
    }
}
