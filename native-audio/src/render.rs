// SPDX-License-Identifier: GPL-3.0-or-later

//! The bounded PCM handoff between a decode/DSP worker and a device callback.

use std::{
    collections::VecDeque,
    io,
    sync::{
        Condvar, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rtrb::{Consumer, Producer, RingBuffer};

const CLOCK_SPANS: usize = 64;
const WORK_FRAMES: usize = 512;
const LATE_BLOCKS: usize = 8;

#[derive(Clone, Copy, Default)]
pub struct PcmFrame {
    pub stereo: [f32; 2],
    /// Position in the recording immediately after this frame.
    pub media_end: Duration,
}

/// The frames cross on a lock-free ring, so neither the worker filling it nor
/// a thread asking for the position can make the device callback miss them.
pub struct RenderQueue {
    rate: u32,
    writer: Mutex<Option<Producer<PcmFrame>>>,
    /// Only the device callback locks this.
    reader: Mutex<Reader>,
    clock: Mutex<PresentationClock>,
    produced: AtomicU64,
    /// Set after the last frame was counted in `produced`.
    finished: AtomicBool,
    starved: AtomicBool,
    input_error: OnceLock<io::ErrorKind>,
    cancelled: Mutex<bool>,
    wake: Condvar,
}

struct Reader {
    frames: Consumer<PcmFrame>,
    late: Late,
}

/// Blocks handed to the device that the clock, then being read, has yet to
/// hear of.
#[derive(Default)]
struct Late {
    blocks: [Option<Block>; LATE_BLOCKS],
    count: usize,
}

#[derive(Clone, Copy)]
struct Block {
    frames: u64,
    media_end: Duration,
    at: Instant,
    latency: Option<Duration>,
}

impl Late {
    fn push(&mut self, block: Block) {
        if let Some(slot) = self.blocks.get_mut(self.count) {
            *slot = Some(block);
            self.count += 1;
        } else if let Some(Some(last)) = self.blocks.last_mut() {
            last.frames += block.frames;
            last.media_end = block.media_end;
        }
    }

    fn tell(&mut self, clock: &mut PresentationClock, rate: u32) {
        for slot in &mut self.blocks[..self.count] {
            if let Some(block) = slot.take() {
                clock.submit(block.frames, block.media_end, block.at, block.latency, rate);
            }
        }
        self.count = 0;
    }
}

/// How `RenderQueue::render_with` puts its frames into the device buffer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mix {
    Replace,
    Add,
}

#[derive(Clone, Copy)]
pub struct RenderPosition {
    pub submitted: Duration,
    pub audible: Option<Duration>,
    pub latency: Option<Duration>,
    pub exhausted: bool,
    pub drained: bool,
    pub starved: bool,
    pub input_error: Option<io::ErrorKind>,
}

impl RenderQueue {
    pub fn new(rate: u32, capacity_frames: usize, from: Duration) -> Self {
        assert!(rate > 0);
        let (writer, frames) = RingBuffer::new(capacity_frames.max(2 * WORK_FRAMES));
        Self {
            rate,
            writer: Mutex::new(Some(writer)),
            reader: Mutex::new(Reader {
                frames,
                late: Late::default(),
            }),
            clock: Mutex::new(PresentationClock::new(from)),
            produced: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            starved: AtomicBool::new(true),
            input_error: OnceLock::new(),
            cancelled: Mutex::new(false),
            wake: Condvar::new(),
        }
    }

    /// Runs on a worker. The source fills a block, or returns a shorter block
    /// at EOF. It may block or allocate without tying up the audio callback.
    /// Each queue has one producer. Frames carry monotonic media positions.
    pub fn produce(
        &self,
        mut read: impl FnMut(&mut [PcmFrame]) -> usize,
        terminal_error: impl FnOnce() -> Option<io::ErrorKind>,
    ) {
        let Some(mut writer) = lock(&self.writer).take() else {
            return;
        };
        let mut decoded = [PcmFrame::default(); WORK_FRAMES];
        loop {
            let mut cancelled = lock(&self.cancelled);
            while !*cancelled && writer.slots() < WORK_FRAMES {
                // The device callback does not wake or wait on an OS primitive.
                (cancelled, _) = self
                    .wake
                    .wait_timeout(cancelled, Duration::from_millis(3))
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if *cancelled {
                return;
            }
            drop(cancelled);

            let count = read(&mut decoded);
            if *lock(&self.cancelled) {
                return;
            }
            let (pushed, _) = writer.push_partial_slice(&decoded[..count]);
            debug_assert_eq!(pushed.len(), count);
            self.produced.fetch_add(count as u64, Ordering::Release);
            if count < decoded.len() {
                if let Some(kind) = terminal_error() {
                    let _ = self.input_error.set(kind);
                }
                self.finished.store(true, Ordering::Release);
                return;
            }
        }
    }

    pub fn cancel(&self) {
        *lock(&self.cancelled) = true;
        self.wake.notify_one();
    }

    pub fn resume(&self, paused_at: Instant, now: Instant) {
        lock(&self.clock).resume(paused_at, now);
    }

    pub fn position(&self, paused_at: Option<Instant>) -> RenderPosition {
        let finished = self.finished.load(Ordering::Acquire);
        let produced = self.produced.load(Ordering::Acquire);
        let clock = lock(&self.clock);
        let at = paused_at.unwrap_or_else(Instant::now);
        let exhausted = finished && clock.frames == produced;
        RenderPosition {
            submitted: clock.submitted,
            audible: clock.audible(at),
            latency: clock.latency,
            exhausted,
            drained: exhausted && clock.spans.back().is_none_or(|span| span.end <= at),
            starved: self.starved.load(Ordering::Relaxed),
            input_error: self.input_error.get().copied(),
        }
    }

    /// How many frames are ready to be rendered, for a test that stands in
    /// for the device: asking takes the lock the device's callback needs.
    #[doc(hidden)]
    pub fn buffered(&self) -> usize {
        lock(&self.reader).frames.slots()
    }

    /// Copies into an already silent stereo buffer, as much of it as has been
    /// decoded. This path neither allocates nor waits.
    pub fn render(&self, output: &mut [f32], gain: f32, at: Instant, latency: Option<Duration>) {
        self.render_with(output, |_| gain, Mix::Replace, at, latency);
    }

    /// Like `render`, with a gain for each device frame (by its index in
    /// `output`), either replacing what `output` holds or added to it, so
    /// two queues can share one buffer in a crossfade. Frames at zero gain
    /// are consumed without being heard.
    pub fn render_with(
        &self,
        output: &mut [f32],
        gain: impl Fn(usize) -> f32,
        mix: Mix,
        at: Instant,
        latency: Option<Duration>,
    ) {
        let mut reader = match self.reader.try_lock() {
            Ok(reader) => reader,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        let Reader { frames, late } = &mut *reader;
        let (output, _) = output.as_chunks_mut::<2>();
        // Read first: what a producer adds before it finishes is then seen.
        let finished = self.finished.load(Ordering::Acquire);
        let count = output.len().min(frames.slots());
        let mut media_end = None;
        if let Ok(chunk) = frames.read_chunk(count) {
            for (index, (device, frame)) in output.iter_mut().zip(chunk).enumerate() {
                let [left, right] = frame.stereo;
                let gain = gain(index);
                let played = if gain == 0.0 {
                    [0.0; 2]
                } else {
                    [left * gain, right * gain]
                };
                *device = match mix {
                    Mix::Replace => played,
                    Mix::Add => [device[0] + played[0], device[1] + played[1]],
                };
                media_end = Some(frame.media_end);
            }
        }
        if let Some(media_end) = media_end {
            late.push(Block {
                frames: count as u64,
                media_end,
                at,
                latency,
            });
        }
        if late.count > 0
            && let Ok(mut clock) = self.clock.try_lock()
        {
            late.tell(&mut clock, self.rate);
        }
        self.starved
            .store(count < output.len() && !finished, Ordering::Relaxed);
    }
}

struct PresentationClock {
    /// Frames handed to the device.
    frames: u64,
    submitted: Duration,
    latency: Option<Duration>,
    spans: VecDeque<Span>,
}

struct Span {
    from: Duration,
    to: Duration,
    start: Instant,
    end: Instant,
    estimated: bool,
}

impl PresentationClock {
    fn new(from: Duration) -> Self {
        Self {
            frames: 0,
            submitted: from,
            latency: None,
            spans: VecDeque::with_capacity(CLOCK_SPANS),
        }
    }

    fn submit(
        &mut self,
        frames: u64,
        media_end: Duration,
        at: Instant,
        latency: Option<Duration>,
        rate: u32,
    ) {
        self.frames += frames;
        let estimate = latency.and_then(|delay| at.checked_add(delay));
        let proposed = estimate.unwrap_or(at);
        // Backend estimates can jitter. Adjacent buffers play in queue order.
        let start = self
            .spans
            .back()
            .map_or(proposed, |span| span.end.max(proposed));
        let end = start.checked_add(frame_time(frames, rate)).unwrap_or(start);
        if self.spans.len() == CLOCK_SPANS {
            self.spans.pop_front();
        }
        let to = self.submitted.max(media_end);
        self.spans.push_back(Span {
            from: self.submitted,
            to,
            start,
            end,
            estimated: estimate.is_some(),
        });
        self.submitted = to;
        self.latency = latency.filter(|_| estimate.is_some());
    }

    fn audible(&self, at: Instant) -> Option<Duration> {
        let span = self.spans.iter().rev().find(|span| span.start <= at)?;
        if !span.estimated {
            return None;
        }
        if at >= span.end {
            return Some(span.to);
        }
        let elapsed = at.duration_since(span.start).as_secs_f64();
        let total = span.end.duration_since(span.start).as_secs_f64();
        Some(span.from + (span.to - span.from).mul_f64(elapsed / total))
    }

    fn resume(&mut self, paused_at: Instant, resumed_at: Instant) {
        let paused_for = resumed_at.saturating_duration_since(paused_at);
        for span in self
            .spans
            .iter_mut()
            .rev()
            .take_while(|span| span.end > paused_at)
        {
            if let (Some(start), Some(end)) = (
                span.start.checked_add(paused_for),
                span.end.checked_add(paused_for),
            ) {
                span.start = start;
                span.end = end;
            }
        }
    }
}

pub fn frame_time(frames: u64, rate: u32) -> Duration {
    let rate = u64::from(rate);
    Duration::from_secs(frames / rate)
        + Duration::from_nanos((frames % rate) * 1_000_000_000 / rate)
}

/// For a device callback: a mutex that others only ever hold for a few
/// instructions, without sleeping for it.
pub fn lock_soon<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    for _ in 0..2_000 {
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
        }
    }
    None
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_uses_committed_frames_and_leaves_underrun_as_silence() {
        let buffer = RenderQueue::new(1_000, 512, Duration::from_millis(500));
        buffer.produce(
            |pcm| {
                pcm[0] = PcmFrame {
                    stereo: [0.5, -0.5],
                    media_end: Duration::from_millis(502),
                };
                1
            },
            || None,
        );

        let mut output = [0.0; 4];
        let now = Instant::now();
        buffer.render(&mut output, 1.0, now, Some(Duration::from_millis(10)));
        assert_eq!(output, [0.5, -0.5, 0.0, 0.0]);
        let queued = buffer.position(Some(now));
        assert_eq!(queued.submitted, Duration::from_millis(502));
        assert_eq!(queued.audible, None);
        assert!(queued.exhausted && !queued.drained);
        let played = buffer.position(Some(now + Duration::from_millis(11)));
        assert_eq!(played.audible, Some(Duration::from_millis(502)));
        assert!(played.drained);
    }

    #[test]
    fn a_busy_clock_costs_no_audio_and_hears_of_it_later() {
        let buffer = RenderQueue::new(1_000, 512, Duration::ZERO);
        let mut made = 0;
        buffer.produce(
            |pcm| {
                for frame in &mut pcm[..40] {
                    made += 1;
                    *frame = PcmFrame {
                        stereo: [0.5; 2],
                        media_end: frame_time(made, 1_000),
                    };
                }
                40
            },
            || None,
        );
        let now = Instant::now();
        let mut output = [0.0; 4];
        {
            let _busy = lock(&buffer.clock);
            // more callbacks than are kept apart
            for _ in 0..LATE_BLOCKS + 4 {
                output.fill(0.0);
                buffer.render(&mut output, 1.0, now, Some(Duration::ZERO));
                assert_eq!(output, [0.5; 4]);
            }
        }
        let before = buffer.position(Some(now));
        assert_eq!(before.submitted, Duration::ZERO);
        let mut rest = [0.0; 40];
        buffer.render(&mut rest, 1.0, now, Some(Duration::ZERO));
        assert_eq!(rest[31], 0.5);
        assert_eq!(rest[32], 0.0);
        let after = buffer.position(Some(now + Duration::from_millis(40)));
        assert_eq!(after.submitted, Duration::from_millis(40));
        assert!(after.exhausted && after.drained);
    }

    #[test]
    fn nothing_is_lost_while_the_worker_and_the_ui_are_busy() {
        use std::sync::Arc;

        const FRAMES: u64 = 200_000;
        let queue = Arc::new(RenderQueue::new(48_000, 4_096, Duration::ZERO));
        let producer = Arc::clone(&queue);
        let worker = std::thread::spawn(move || {
            let mut made = 0;
            producer.produce(
                |out| {
                    let count = out.len().min((FRAMES - made) as usize);
                    for frame in &mut out[..count] {
                        made += 1;
                        *frame = PcmFrame {
                            stereo: [made as f32; 2],
                            media_end: frame_time(made, 48_000),
                        };
                    }
                    count
                },
                || None,
            );
        });
        let watched = Arc::clone(&queue);
        let watcher = std::thread::spawn(move || while !watched.position(None).exhausted {});
        let mut output = [0.0; 256];
        let mut next = 1.0;
        while next <= FRAMES as f32 {
            output.fill(0.0);
            queue.render(&mut output, 1.0, Instant::now(), None);
            // what there is comes whole and in order, then silence
            let mut ended = false;
            for frame in output.as_chunks::<2>().0 {
                if frame[0] == 0.0 {
                    ended = true;
                } else {
                    assert!(!ended);
                    assert_eq!(frame[0], next);
                    next += 1.0;
                }
            }
        }
        // the last block may have met a busy clock
        while !queue.position(None).exhausted {
            queue.render(&mut output, 1.0, Instant::now(), None);
        }
        worker.join().unwrap();
        watcher.join().unwrap();
    }

    #[test]
    fn clock_maps_speed_changes_and_pauses_without_advancing_on_silence() {
        let now = Instant::now();
        let mut clock = PresentationClock::new(Duration::from_millis(300));
        clock.submit(
            20,
            Duration::from_millis(340),
            now,
            Some(Duration::from_millis(10)),
            1_000,
        );
        let paused = now + Duration::from_millis(15);
        let resumed = now + Duration::from_millis(60);
        assert_eq!(clock.audible(paused), Some(Duration::from_millis(310)));
        clock.resume(paused, resumed);
        assert_eq!(clock.audible(resumed), Some(Duration::from_millis(310)));
        clock.submit(
            20,
            Duration::from_millis(350),
            now + Duration::from_millis(90),
            Some(Duration::ZERO),
            1_000,
        );
        assert_eq!(
            clock.audible(now + Duration::from_millis(80)),
            Some(Duration::from_millis(340))
        );
        assert_eq!(
            clock.audible(now + Duration::from_millis(100)),
            Some(Duration::from_millis(345))
        );
    }

    #[test]
    fn two_queues_mix_into_one_buffer_with_their_own_gains() {
        let queue = |value: f32| {
            let queue = RenderQueue::new(1_000, 512, Duration::ZERO);
            queue.produce(
                |out| {
                    for (index, frame) in out.iter_mut().take(4).enumerate() {
                        *frame = PcmFrame {
                            stereo: [value, -value],
                            media_end: frame_time(index as u64 + 1, 1_000),
                        };
                    }
                    4
                },
                || None,
            );
            queue
        };
        let (outgoing, incoming) = (queue(1.0), queue(0.5));
        let mut output = [0.0; 8];
        let now = Instant::now();
        incoming.render_with(
            &mut output,
            |index| index as f32 / 4.0,
            Mix::Replace,
            now,
            None,
        );
        outgoing.render_with(
            &mut output,
            |index| 1.0 - index as f32 / 4.0,
            Mix::Add,
            now,
            None,
        );
        let left: Vec<f32> = output.iter().step_by(2).copied().collect();
        assert_eq!(left, vec![1.0, 0.875, 0.75, 0.625]);
        assert_eq!(output[1], -1.0);
        assert!(outgoing.position(None).exhausted && incoming.position(None).exhausted);
    }

    #[test]
    fn muting_consumes_frames_and_masks_nonfinite_pcm() {
        let buffer = RenderQueue::new(48_000, 512, Duration::ZERO);
        buffer.produce(
            |out| {
                out[0] = PcmFrame {
                    stereo: [0.5, f32::NAN],
                    media_end: frame_time(1, 48_000),
                };
                1
            },
            || Some(io::ErrorKind::TimedOut),
        );
        let mut output = [1.0; 2];
        buffer.render(&mut output, 0.0, Instant::now(), None);
        assert_eq!(output, [0.0; 2]);
        let snapshot = buffer.position(None);
        assert_eq!(snapshot.submitted, Duration::from_nanos(20_833));
        assert_eq!(snapshot.input_error, Some(io::ErrorKind::TimedOut));
    }
}
