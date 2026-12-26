use std::collections::VecDeque;
use std::io::{self, Cursor, Read};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

const BLOCKS_PER_SECOND: usize = 20;
const MAX_QUEUE_BYTES: usize = 32 * 1024 * 1024;

pub(super) struct BufferedPcm {
    current: Cursor<Vec<u8>>,
    queue: Receiver<io::Result<Vec<u8>>>,
    refill_blocks: usize,
    ready: VecDeque<io::Result<Vec<u8>>>,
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
        remote: bool,
    ) -> io::Result<Self> {
        let frame = usize::from(channels) * usize::from(sample_bytes);
        let block = (rate as usize / BLOCKS_PER_SECOND)
            .clamp(1, MAX_QUEUE_BYTES / BLOCKS_PER_SECOND / frame)
            * frame;
        let ahead = if remote { 30 } else { 10 };
        let prime = if remote {
            2 * BLOCKS_PER_SECOND
        } else {
            BLOCKS_PER_SECOND / 2
        };
        // Bound memory even for multichannel audio at high sample rates.
        let capacity = MAX_QUEUE_BYTES / block;
        let prime = prime.min(capacity / 2);
        let queue_blocks = (ahead * BLOCKS_PER_SECOND).min(capacity - prime);

        // Prime before starting the device. Short tracks return as soon as FFmpeg closes.
        let initial = read_block(&mut decoded, block * prime)?;
        let (send, queue) = mpsc::sync_channel(queue_blocks);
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
            refill_blocks: if remote { prime } else { 0 },
            ready: VecDeque::new(),
        })
    }

    fn receive(&self) -> io::Result<Vec<u8>> {
        self.queue.recv().map_err(|_| disconnected())?
    }

    fn next_block(&mut self) -> io::Result<Vec<u8>> {
        if let Some(block) = self.ready.pop_front() {
            return block;
        }
        if self.refill_blocks == 0 {
            return self.receive();
        }
        match self.queue.recv_timeout(Duration::from_millis(100)) {
            Ok(block) => return block,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(disconnected()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        self.refill()
    }

    fn refill(&mut self) -> io::Result<Vec<u8>> {
        // After an underrun, rebuild the startup reserve before resuming.
        // Keep a short tail ahead of its EOF or error, in the original order.
        let first = self.receive()?;
        if !first.is_empty() {
            for _ in 1..self.refill_blocks {
                let block = self.receive();
                let finished = !matches!(&block, Ok(bytes) if !bytes.is_empty());
                self.ready.push_back(block);
                if finished {
                    break;
                }
            }
        }
        Ok(first)
    }
}

fn disconnected() -> io::Error {
    io::Error::other("Remplissage du tampon audio interrompu.")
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
            self.current = Cursor::new(self.next_block()?);
        }
        self.current.read(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_underrun_rebuilds_reserve_and_preserves_a_short_tail() {
        let (send, queue) = mpsc::channel();
        let mut pcm = BufferedPcm {
            current: Cursor::new(vec![1]),
            queue,
            refill_blocks: 3,
            ready: VecDeque::new(),
        };
        for n in 2..=5 {
            send.send(Ok(vec![n])).unwrap();
        }
        send.send(Ok(Vec::new())).unwrap();
        assert_eq!(pcm.refill().unwrap(), [2]);
        assert_eq!(pcm.ready.len(), 2);
        assert_eq!(pcm.next_block().unwrap(), [3]);
        assert_eq!(pcm.next_block().unwrap(), [4]);
        assert_eq!(pcm.refill().unwrap(), [5]);
        assert!(pcm.next_block().unwrap().is_empty());
    }

    #[test]
    fn preserves_short_tracks_and_partial_final_blocks() {
        for len in [0, 12, 200, 2012, 9000] {
            let bytes: Vec<_> = (0..len).map(|i| i as u8).collect();
            for remote in [false, true] {
                let mut pcm =
                    BufferedPcm::new(Cursor::new(bytes.clone()), 100, 2, 2, remote).unwrap();
                let mut played = Vec::new();
                io::copy(&mut pcm, &mut played).unwrap();
                assert_eq!(played, bytes);
                assert_eq!(pcm.read(&mut [0]).unwrap(), 0);
            }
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
        let input = io::repeat(42).take(12_000).chain(Stall(notify, wait));
        let mut pcm = BufferedPcm::new(input, 100, 2, 2, true).unwrap();
        assert_eq!(pcm.current.get_ref().len(), 800);
        stalled.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut audio = [0; 12_000];
        pcm.read_exact(&mut audio).unwrap();
        assert_eq!(audio, [42; 12_000]);
        resume.send(()).unwrap();
        assert_eq!(
            pcm.read(&mut [0]).unwrap_err().to_string(),
            "decoder failed"
        );
    }
}
