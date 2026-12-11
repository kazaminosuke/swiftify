/*
 * Swiftify, a spotify player for desktop
 * Copyright (C) 2026  shred0s
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! Desktop CPAL outputs for Spotify streams and buffered local/live sources.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rodio::{
    Source,
    cpal::{self, traits::StreamTrait},
};
use swiftify_native_audio::{
    media::{MediaCancellation, ReadFailure},
    render::{Mix, PcmFrame, RenderPosition, RenderQueue, frame_time, lock_soon},
};

#[cfg(feature = "spotify")]
pub(crate) fn open_stereo_stream<F>(mut fill: F) -> Option<(rodio::cpal::Stream, u32)>
where
    F: FnMut(&mut [f32]) + Clone + Send + 'static,
{
    swiftify_native_audio::device::open_stereo_stream(move |output, _| fill(output), |_| {})
}

/// a source the device reads a block at a time
pub(crate) trait BlockSource: Iterator<Item = f32> + Send {
    /// interleaved samples, as many as fit; fewer only at its end
    fn read(&mut self, out: &mut [f32]) -> usize {
        let mut count = 0;
        while count < out.len() {
            let Some(sample) = self.next() else {
                break;
            };
            out[count] = sample;
            count += 1;
        }
        count
    }
}

impl BlockSource for std::vec::IntoIter<f32> {}

/// Owns the device on its control thread. Local decoding, buffering and DSP
/// run on a source worker, with the same PCM handoff as the native player.
pub(crate) struct LocalOutput {
    shared: Arc<LocalShared>,
    commands: mpsc::Sender<bool>,
    rate: u32,
}

struct LocalShared {
    /// what the rest of the app knows of playback. locked before `slot`
    control: Mutex<Control>,
    /// what the device plays. its callback needs this one, so others hold it
    /// only to put something in or take it out
    slot: Mutex<Slot>,
    /// a crossfade in `slot` is over
    faded: AtomicBool,
    volume: AtomicU32,
    lost: AtomicBool,
}

struct Control {
    queue: Option<Arc<RenderQueue>>,
    paused_at: Option<Instant>,
    reported_end: bool,
}

struct Slot {
    source: Option<OutputSource>,
    /// the song `source` took over from, fading out under it
    fade: Option<Fade>,
    paused: bool,
}

/// An outgoing song in a crossfade. The device callback counts the frames it
/// has played, so the curve follows what is heard, pauses included; the
/// control side drops it once `done`, since dropping joins its worker.
struct Fade {
    source: OutputSource,
    elapsed: u64,
    length: u64,
    done: bool,
}

impl Fade {
    /// equal power: the two gains' squares sum to one all the way through,
    /// so uncorrelated songs keep their loudness across the overlap
    fn gains(&self, frame: usize) -> (f32, f32) {
        let progress = ((self.elapsed + frame as u64) as f64 / self.length as f64).min(1.0);
        let angle = progress * std::f64::consts::FRAC_PI_2;
        (angle.cos() as f32, angle.sin() as f32)
    }
}

/// What an install replaced, to be dropped after the slot is released.
#[must_use]
pub(crate) struct Retired {
    _source: Option<OutputSource>,
    _fade: Option<OutputSource>,
}

pub(crate) struct OutputSource {
    pub(crate) queue: Arc<RenderQueue>,
    worker: Option<JoinHandle<()>>,
    cancellation: MediaCancellation,
}

impl Drop for OutputSource {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.queue.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl LocalShared {
    fn control(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn fill(&self, out: &mut [f32], timing: &cpal::OutputCallbackInfo) {
        out.fill(0.0);
        if self.lost.load(Ordering::Acquire) {
            return;
        }
        let Some(mut slot) = lock_soon(&self.slot) else {
            return;
        };
        let volume = f32::from_bits(self.volume.load(Ordering::Relaxed));
        let timestamp = timing.timestamp();
        let latency = timestamp.playback.duration_since(&timestamp.callback);
        slot.render(out, volume, Instant::now(), latency);
        if slot.fade.as_ref().is_some_and(|fade| fade.done) {
            self.faded.store(true, Ordering::Release);
        }
    }
}

impl Slot {
    /// the device's buffer, already silent: the song, and under it the one
    /// it is taking over from while they crossfade
    fn render(&mut self, out: &mut [f32], volume: f32, now: Instant, latency: Option<Duration>) {
        if self.paused {
            return;
        }
        let fading = self.fade.as_mut().filter(|fade| !fade.done);
        match (&self.source, fading) {
            (Some(source), Some(fade)) => {
                source.queue.render_with(out, |frame| volume * fade.gains(frame).1, Mix::Replace, now, latency);
                fade.source.queue.render_with(out, |frame| volume * fade.gains(frame).0, Mix::Add, now, latency);
                fade.elapsed += (out.len() / 2) as u64;
                fade.done = fade.elapsed >= fade.length;
            }
            (Some(source), None) => source.queue.render(out, volume, now, latency),
            (None, _) => {}
        }
    }

    fn install(&mut self, source: OutputSource) -> Retired {
        Retired {
            _fade: self.fade.take().map(|fade| fade.source),
            _source: self.source.replace(source),
        }
    }

    fn crossfade(&mut self, source: OutputSource, frames: u64) -> Retired {
        let outgoing = self.source.replace(source);
        let previous = std::mem::replace(
            &mut self.fade,
            outgoing.map(|source| Fade { source, elapsed: 0, length: frames.max(1), done: false }),
        );
        Retired { _source: None, _fade: previous.map(|fade| fade.source) }
    }
}

/// drops what an output let go of off the calling thread: joining a worker
/// that is reading from the network can take a moment
fn retire(source: OutputSource) {
    if let Err(error) = thread::Builder::new()
        .name("swiftify-retire".to_owned())
        .spawn(move || drop(source))
    {
        drop(error);
    }
}

impl LocalOutput {
    pub(crate) fn open() -> Option<Self> {
        let shared = Arc::new(LocalShared {
            volume: AtomicU32::new(1.0_f32.to_bits()),
            lost: AtomicBool::new(false),
            slot: Mutex::new(Slot {
                source: None,
                fade: None,
                paused: true,
            }),
            faded: AtomicBool::new(false),
            control: Mutex::new(Control {
                queue: None,
                paused_at: Some(Instant::now()),
                reported_end: false,
            }),
        });
        let (commands, received) = mpsc::channel::<bool>();
        let (opened, opening) = mpsc::sync_channel(1);
        let filled = Arc::clone(&shared);
        let failed = Arc::clone(&shared);
        let controlled = Arc::clone(&shared);
        thread::Builder::new()
            .name("swiftify-local-output".to_owned())
            .spawn(move || {
                let Some((stream, rate)) = swiftify_native_audio::device::open_stereo_stream(
                    move |out, timing| filled.fill(out, timing),
                    move |_| failed.lost.store(true, Ordering::Release),
                ) else {
                    let _ = opened.send(None);
                    return;
                };
                let _ = opened.send(Some(rate));
                while let Ok(play) = received.recv() {
                    let stopped = if play {
                        stream.play().is_err()
                    } else {
                        stream.pause().is_err()
                    };
                    if stopped {
                        controlled.lost.store(true, Ordering::Release);
                    }
                }
            })
            .ok()?;
        let rate = opening.recv().ok()??;
        Some(Self {
            shared,
            commands,
            rate,
        })
    }

    fn command(&self, control: &mut Control, play: bool) {
        let now = Instant::now();
        if play {
            if let Some(paused) = control.paused_at.take() {
                let queues = {
                    let slot = self.shared.slot();
                    [slot.source.as_ref(), slot.fade.as_ref().map(|fade| &fade.source)]
                        .map(|source| source.map(|source| Arc::clone(&source.queue)))
                };
                for queue in queues.into_iter().flatten() {
                    queue.resume(paused, now);
                }
            }
        } else {
            control.paused_at.get_or_insert(now);
        }
        self.shared.slot().paused = !play;
        if self.commands.send(play).is_err() {
            self.shared.lost.store(true, Ordering::Release);
        }
    }

    pub(crate) fn prepare(
        &self,
        offset: Duration,
        capacity_frames: usize,
        read: impl FnMut(&mut [PcmFrame]) -> usize + Send + 'static,
    ) -> Result<OutputSource, String> {
        self.prepare_media(
            offset,
            capacity_frames,
            read,
            MediaCancellation::default(),
            ReadFailure::default(),
        )
    }

    pub(crate) fn prepare_media(
        &self,
        offset: Duration,
        capacity_frames: usize,
        read: impl FnMut(&mut [PcmFrame]) -> usize + Send + 'static,
        cancellation: MediaCancellation,
        failure: ReadFailure,
    ) -> Result<OutputSource, String> {
        let queue = Arc::new(RenderQueue::new(self.rate, capacity_frames, offset));
        let producer = Arc::clone(&queue);
        let worker = thread::Builder::new()
            .name("swiftify-local-pcm".to_owned())
            .spawn(move || producer.produce(read, || failure.kind()))
            .map_err(|err| format!("could not start audio worker: {err}"))?;
        Ok(OutputSource {
            queue,
            worker: Some(worker),
            cancellation,
        })
    }

    /// plays `source` in place of what played, and of any fade still running
    pub(crate) fn install(&self, source: OutputSource) -> Retired {
        let mut control = self.shared.control();
        control.queue = Some(Arc::clone(&source.queue));
        control.reported_end = false;
        if let Some(paused) = &mut control.paused_at {
            *paused = Instant::now();
        }
        self.shared.slot().install(source)
    }

    /// starts `source` under what is playing, which fades out over `length`
    /// as `source` fades in. what was playing becomes the fade, so its
    /// queue no longer reports a position or an end
    pub(crate) fn crossfade(&self, source: OutputSource, length: Duration) -> Retired {
        let frames = (length.as_secs_f64() * f64::from(self.rate)).round() as u64;
        let mut control = self.shared.control();
        control.queue = Some(Arc::clone(&source.queue));
        control.reported_end = false;
        self.shared.slot().crossfade(source, frames)
    }

    /// whether the device is playing rather than paused
    pub(crate) fn is_playing(&self) -> bool {
        self.shared.control().paused_at.is_none()
    }

    pub(crate) fn append<S>(&self, source: S) -> Result<(), String>
    where
        S: Source<Item = f32> + BlockSource + 'static,
    {
        let channels = usize::from(source.channels()).max(1);
        let rate = self.rate;
        let from = source.sample_rate().max(1);
        let mut source = LocalStream::new(Box::new(source), channels, from, rate);
        let mut frame_index = 0;
        let mut output_samples = [0.0; 1_024];
        let prepared = self.prepare(Duration::ZERO, 1_024, move |out| {
            let sample_count = source.fill(&mut output_samples[..out.len() * 2], 1.0);
            let frames = &output_samples[..sample_count].as_chunks::<2>().0;
            for (target, samples) in out.iter_mut().zip(frames.iter()) {
                frame_index += 1;
                *target = PcmFrame {
                    stereo: *samples,
                    media_end: frame_time(frame_index, rate),
                };
            }
            frames.len()
        })?;
        let retired = self.install(prepared);
        drop(retired);
        Ok(())
    }

    pub(crate) fn stop(&self) {
        let previous = {
            let mut control = self.shared.control();
            self.command(&mut control, false);
            control.queue = None;
            let mut slot = self.shared.slot();
            Retired { _source: slot.source.take(), _fade: slot.fade.take().map(|fade| fade.source) }
        };
        drop(previous);
    }

    pub(crate) fn play(&self) {
        self.command(&mut self.shared.control(), true);
    }

    pub(crate) fn pause(&self) {
        self.command(&mut self.shared.control(), false);
    }

    pub(crate) fn rate(&self) -> u32 {
        self.rate
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Acquire)
    }

    pub(crate) fn set_volume(&self, volume: f32) {
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn empty(&self) -> bool {
        let control = self.shared.control();
        control
            .queue
            .as_ref()
            .is_none_or(|queue| queue.position(control.paused_at).drained)
    }

    /// also lets go of a crossfade that has finished
    pub(crate) fn position(&self, queue: &Arc<RenderQueue>) -> Option<RenderPosition> {
        if self.shared.faded.swap(false, Ordering::AcqRel) {
            let finished = self.shared.slot().fade.take_if(|fade| fade.done);
            if let Some(fade) = finished {
                retire(fade.source);
            }
        }
        let control = self.shared.control();
        control
            .queue
            .as_ref()
            .filter(|current| Arc::ptr_eq(queue, current))
            .map(|queue| queue.position(control.paused_at))
    }

    pub(crate) fn take_drained(&self, queue: &Arc<RenderQueue>) -> bool {
        let mut control = self.shared.control();
        if self.is_lost()
            || control.reported_end
            || control
                .queue
                .as_ref()
                .is_none_or(|current| !Arc::ptr_eq(queue, current))
        {
            return false;
        }
        let position = queue.position(control.paused_at);
        if !position.drained || position.input_error.is_some() {
            return false;
        }
        control.reported_end = true;
        self.command(&mut control, false);
        true
    }
}

/// a source brought to the device: its channels to two, its rate to the
/// device's, by linear interpolation
struct LocalStream {
    source: Box<dyn BlockSource>,
    /// what was read from the source and not yet played, `buffered` of it
    /// from `taken`
    buffer: Box<[f32]>,
    taken: usize,
    buffered: usize,
    drained: bool,
    channels: usize,
    /// source frames a device frame steps over
    step: f64,
    /// how far from `previous` toward `upcoming` the next frame falls
    position: f64,
    previous: [f32; 2],
    upcoming: Option<[f32; 2]>,
    primed: bool,
    ended: bool,
}

impl LocalStream {
    /// read from the source at a time
    const BLOCK: usize = 4_096;

    fn new(source: Box<dyn BlockSource>, channels: usize, from: u32, to: u32) -> Self {
        Self {
            source,
            buffer: vec![0.0; Self::BLOCK].into_boxed_slice(),
            taken: 0,
            buffered: 0,
            drained: false,
            channels,
            step: f64::from(from) / f64::from(to),
            position: 0.0,
            previous: [0.0; 2],
            upcoming: None,
            primed: false,
            ended: false,
        }
    }

    #[cfg(test)]
    fn ended(&self) -> bool {
        self.ended
    }

    fn next_sample(&mut self) -> Option<f32> {
        if self.taken == self.buffered {
            if self.drained {
                return None;
            }
            self.buffered = self.source.read(&mut self.buffer);
            self.taken = 0;
            self.drained = self.buffered < self.buffer.len();
            if self.buffered == 0 {
                return None;
            }
        }
        let sample = self.buffer[self.taken];
        self.taken += 1;
        Some(sample)
    }

    /// a frame of the source, as stereo
    fn read(&mut self) -> Option<[f32; 2]> {
        let left = self.next_sample()?;
        if self.channels == 1 {
            return Some([left, left]);
        }
        let right = self.next_sample()?;
        for _ in 2..self.channels {
            self.next_sample();
        }
        Some([left, right])
    }

    fn next_frame(&mut self) -> Option<[f32; 2]> {
        if self.ended {
            return None;
        }
        if self.step == 1.0 {
            let frame = self.read();
            self.ended = frame.is_none();
            return frame;
        }
        if !self.primed {
            self.primed = true;
            let Some(first) = self.read() else {
                self.ended = true;
                return None;
            };
            self.previous = first;
            self.upcoming = self.read();
        }
        let frame = match self.upcoming {
            Some(upcoming) => {
                let fraction = self.position as f32;
                [
                    self.previous[0] + (upcoming[0] - self.previous[0]) * fraction,
                    self.previous[1] + (upcoming[1] - self.previous[1]) * fraction,
                ]
            }
            // the source's last frame, once
            None if self.position == 0.0 => self.previous,
            None => {
                self.ended = true;
                return None;
            }
        };
        self.position += self.step;
        while self.position >= 1.0 {
            let Some(upcoming) = self.upcoming else {
                self.ended = true;
                break;
            };
            self.previous = upcoming;
            self.upcoming = self.read();
            self.position -= 1.0;
        }
        Some(frame)
    }

    /// stereo at the device's rate, as it comes: copied a run at a time
    fn copy(&mut self, out: &mut [f32], volume: f32) -> usize {
        let mut written = 0;
        while written < out.len() {
            if self.taken == self.buffered && self.next_sample().map(|_| self.taken -= 1).is_none()
            {
                self.ended = true;
                break;
            }
            let run = (out.len() - written).min(self.buffered - self.taken);
            for (to, from) in out[written..written + run]
                .iter_mut()
                .zip(&self.buffer[self.taken..self.taken + run])
            {
                *to = from * volume;
            }
            self.taken += run;
            written += run;
        }
        written
    }

    /// interleaved stereo, as much as the source has left; how many samples
    fn fill(&mut self, out: &mut [f32], volume: f32) -> usize {
        if self.step == 1.0 && self.channels == 2 && !self.ended {
            return self.copy(out, volume);
        }
        let mut written = 0;
        while written + 2 <= out.len() {
            let Some([left, right]) = self.next_frame() else {
                break;
            };
            out[written] = left * volume;
            out[written + 1] = right * volume;
            written += 2;
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::{Fade, LocalStream, OutputSource, Slot};
    use std::{sync::Arc, time::{Duration, Instant}};
    use swiftify_native_audio::{
        media::MediaCancellation,
        render::{PcmFrame, RenderQueue, frame_time},
    };

    /// a song of `frames` frames at `level` on both sides, already decoded
    fn steady(level: f32, frames: usize) -> OutputSource {
        // room for the empty block that ends it, as well
        let queue = Arc::new(RenderQueue::new(1_000, frames + 1_024, Duration::ZERO));
        let mut made = 0;
        queue.produce(
            |out| {
                let count = out.len().min(frames - made);
                for frame in &mut out[..count] {
                    made += 1;
                    *frame = PcmFrame { stereo: [level; 2], media_end: frame_time(made as u64, 1_000) };
                }
                count
            },
            || None,
        );
        OutputSource { queue, worker: None, cancellation: MediaCancellation::default() }
    }

    #[test]
    fn a_crossfade_keeps_the_power_and_hands_over_to_the_new_song() {
        let mut slot = Slot { source: Some(steady(1.0, 2_048)), fade: None, paused: false };
        let incoming = steady(1.0, 2_048);
        let queue = Arc::clone(&incoming.queue);
        let retired = slot.crossfade(incoming, 400);
        drop(retired);
        let mut out = vec![0.0_f32; 2 * 100];
        let now = Instant::now();
        let mut left = Vec::new();
        for _ in 0..5 {
            out.fill(0.0);
            slot.render(&mut out, 1.0, now, Some(Duration::ZERO));
            left.extend(out.iter().step_by(2).copied());
        }
        // two uncorrelated songs would add in power; equal ones add in
        // amplitude, so the sum is cos + sin: 1 at the ends, √2 halfway
        assert!((left[0] - 1.0).abs() < 1e-3, "{}", left[0]);
        assert!((left[200] - std::f32::consts::SQRT_2).abs() < 1e-2, "{}", left[200]);
        assert!((left[450] - 1.0).abs() < 1e-6);
        let Fade { elapsed, done, .. } = slot.fade.as_ref().unwrap();
        assert!(*done && *elapsed == 400);
        // the new song's clock started with it
        assert_eq!(queue.position(None).submitted, Duration::from_millis(500));
        // a pause holds both
        slot.paused = true;
        out.fill(0.0);
        slot.render(&mut out, 1.0, now, None);
        assert!(out.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn installing_a_song_ends_a_crossfade() {
        let mut slot = Slot { source: Some(steady(1.0, 1_024)), fade: None, paused: false };
        drop(slot.crossfade(steady(0.5, 1_024), 1_000));
        assert!(slot.fade.is_some());
        drop(slot.install(steady(0.25, 1_024)));
        assert!(slot.fade.is_none());
        let mut out = vec![0.0_f32; 8];
        slot.render(&mut out, 1.0, Instant::now(), None);
        assert_eq!(out[0], 0.25);
    }

    fn stream(samples: Vec<f32>, channels: usize, from: u32, to: u32) -> LocalStream {
        LocalStream::new(Box::new(samples.into_iter()), channels, from, to)
    }

    fn drain(stream: &mut LocalStream) -> Vec<f32> {
        let mut out = Vec::new();
        let mut block = [0.0_f32; 64];
        loop {
            let written = stream.fill(&mut block, 1.0);
            out.extend_from_slice(&block[..written]);
            if written < block.len() {
                return out;
            }
        }
    }

    #[test]
    fn a_source_at_the_devices_rate_plays_as_it_is() {
        let samples: Vec<f32> = (0..200).map(|index| index as f32).collect();
        let mut played = stream(samples.clone(), 2, 48_000, 48_000);
        assert_eq!(drain(&mut played), samples);
        assert!(played.ended());
    }

    #[test]
    fn mono_plays_on_both_sides() {
        let mut played = stream(vec![0.25, 0.5], 1, 44_100, 44_100);
        assert_eq!(drain(&mut played), vec![0.25, 0.25, 0.5, 0.5]);
    }

    #[test]
    fn a_ramp_stays_a_ramp_at_another_rate() {
        // a ramp in frames, 44.1 khz to 48: every frame played lies on it,
        // and they run from its first frame to its last, as many as the
        // ratio says
        let frames = 4_410;
        let samples: Vec<f32> = (0..frames)
            .flat_map(|index| [index as f32, -(index as f32)])
            .collect();
        let played = drain(&mut stream(samples, 2, 44_100, 48_000));
        let count = played.len() / 2;
        assert!((count as i64 - 4_800).abs() <= 1, "{count} frames");
        let step = 44_100.0 / 48_000.0;
        for (index, frame) in played.as_chunks::<2>().0.iter().enumerate() {
            let expected = index as f32 * step;
            assert!(
                (frame[0] - expected).abs() < 1e-2,
                "frame {index}: {} for {expected}",
                frame[0]
            );
            assert!((frame[1] + expected).abs() < 1e-2);
        }
    }

    #[test]
    fn surround_keeps_its_front_pair() {
        let mut played = stream(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 6, 48_000, 48_000);
        assert_eq!(drain(&mut played), vec![1.0, 2.0]);
    }
}
