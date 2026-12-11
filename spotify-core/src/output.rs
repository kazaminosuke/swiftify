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

use crate::automix::Meeting;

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
    /// what the new song plays into before it is mixed in
    mixing: Vec<f32>,
    /// the song `source` took over from, fading out under it
    fade: Option<Fade>,
    paused: bool,
}

/// An outgoing song in a crossfade. The device callback counts the frames it
/// has played, so the curve follows what is heard, pauses included; the
/// control side drops it once `done`, since dropping joins its worker.
struct Fade {
    source: OutputSource,
    /// how long before the new song starts, so that their beats meet
    wait: u64,
    elapsed: u64,
    length: u64,
    done: bool,
    /// in step, only one of the two has the bass at a time
    basses: Option<[BassCut; 2]>,
}

/// Takes the bass out of a song, or puts it back: two first-order shelves.
#[derive(Clone, Copy)]
struct BassCut {
    pole: f32,
    low: [[f32; 2]; 2],
}

impl BassCut {
    const HZ: f32 = 150.0;

    fn new(rate: u32) -> Self {
        Self { pole: 1.0 - (-std::f32::consts::TAU * Self::HZ / rate as f32).exp(), low: [[0.0; 2]; 2] }
    }

    fn process(&mut self, frame: [f32; 2], cut: f32) -> [f32; 2] {
        let mut out = frame;
        for (channel, value) in out.iter_mut().enumerate() {
            for stage in &mut self.low {
                stage[channel] += (*value - stage[channel]) * self.pole;
                *value -= stage[channel] * cut;
            }
        }
        out
    }
}

impl Fade {
    /// equal power: the two gains' squares sum to one all the way through,
    /// so uncorrelated songs keep their loudness across the overlap
    fn gains(&self, frame: usize) -> (f32, f32) {
        let progress = ((self.elapsed + frame as u64) as f64 / self.length as f64).min(1.0);
        let angle = progress * std::f64::consts::FRAC_PI_2;
        (angle.cos() as f32, angle.sin() as f32)
    }

    /// how much of its bass the new song is without: all of it at first,
    /// and none after the middle, where the old one loses its own
    fn bass_cut(&self, frame: usize) -> f32 {
        let progress = (self.elapsed + frame as u64) as f64 / self.length as f64;
        ((0.5 - progress) / 0.1 + 0.5).clamp(0.0, 1.0) as f32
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
        let mut out = out;
        if let Some(fade) = self.fade.as_mut().filter(|fade| fade.wait > 0) {
            let frames = fade.wait.min(out.len() as u64 / 2);
            let (before, rest) = out.split_at_mut(frames as usize * 2);
            fade.source.queue.render(before, volume, now, latency);
            fade.wait -= frames;
            if rest.is_empty() {
                return;
            }
            out = rest;
        }
        let fading = self.fade.as_mut().filter(|fade| !fade.done);
        match (&self.source, fading) {
            (Some(source), Some(fade)) => {
                match self.mixing.get_mut(..out.len()) {
                    Some(mixing) if fade.basses.is_some() => {
                        mixing.fill(0.0);
                        source.queue.render_with(mixing, |frame| volume * fade.gains(frame).1, Mix::Replace, now, latency);
                        fade.source.queue.render_with(out, |frame| volume * fade.gains(frame).0, Mix::Replace, now, latency);
                        let mut basses = fade.basses.take();
                        if let Some([incoming, outgoing]) = &mut basses {
                            let (new, _) = mixing.as_chunks::<2>();
                            let (old, _) = out.as_chunks_mut::<2>();
                            for (frame, (old, new)) in old.iter_mut().zip(new).enumerate() {
                                let cut = fade.bass_cut(frame);
                                let [left, right] = incoming.process(*new, cut);
                                let kept = outgoing.process(*old, 1.0 - cut);
                                *old = [kept[0] + left, kept[1] + right];
                            }
                        }
                        fade.basses = basses;
                    }
                    _ => {
                        source.queue.render_with(out, |frame| volume * fade.gains(frame).1, Mix::Replace, now, latency);
                        fade.source.queue.render_with(out, |frame| volume * fade.gains(frame).0, Mix::Add, now, latency);
                    }
                }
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

    /// `meeting` at `rate` frames a second has the two songs' beats meet
    fn crossfade(&mut self, source: OutputSource, frames: u64, meeting: Option<(Meeting, u32)>) -> Retired {
        let outgoing = self.source.replace(source);
        let previous = std::mem::replace(
            &mut self.fade,
            outgoing.map(|source| Fade {
                wait: meeting.map_or(0, |(meeting, rate)| {
                    let wait = meeting.wait(source.queue.position(None).submitted);
                    (wait.as_secs_f64() * f64::from(rate)).round() as u64
                }),
                basses: meeting.map(|(_, rate)| [BassCut::new(rate); 2]),
                source,
                elapsed: 0,
                length: frames.max(1),
                done: false,
            }),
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
                mixing: vec![0.0; 2 * 16_384],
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
    /// with a `meeting` it waits for the beat to start on, and the bass
    /// goes from the one to the other halfway
    pub(crate) fn crossfade(&self, source: OutputSource, length: Duration, meeting: Option<Meeting>) -> Retired {
        let frames = (length.as_secs_f64() * f64::from(self.rate)).round() as u64;
        let mut control = self.shared.control();
        control.queue = Some(Arc::clone(&source.queue));
        control.reported_end = false;
        self.shared.slot().crossfade(source, frames, meeting.map(|meeting| (meeting, self.rate)))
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
    use super::{BassCut, Fade, LocalStream, OutputSource, Slot};
    use crate::automix::{Beats, Meeting};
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
        let mut slot = Slot { source: Some(steady(1.0, 2_048)), mixing: Vec::new(), fade: None, paused: false };
        let incoming = steady(1.0, 2_048);
        let queue = Arc::clone(&incoming.queue);
        let retired = slot.crossfade(incoming, 400, None);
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
    fn a_song_waits_for_the_beat_it_comes_in_on() {
        let mut slot = Slot { source: Some(steady(0.5, 4_096)), mixing: vec![0.0; 512], fade: None, paused: false };
        let now = Instant::now();
        let mut out = vec![0.0_f32; 2 * 100];
        // a tenth of a second of the old song has been heard
        slot.render(&mut out, 1.0, now, Some(Duration::ZERO));
        let incoming = steady(0.5, 2_048);
        let queue = Arc::clone(&incoming.queue);
        // beats at 0.05, 0.55...: the next is at 0.55, and the new song has
        // its first 0.02 s after it starts
        let meeting = Meeting { outgoing: Beats { first: 0.05, period: 0.5 }, tempo: 1.0, lead: 0.02 };
        drop(slot.crossfade(incoming, 400, Some((meeting, 1_000))));
        assert_eq!(slot.fade.as_ref().unwrap().wait, 430);
        for _ in 0..4 {
            out.fill(0.0);
            slot.render(&mut out, 1.0, now, Some(Duration::ZERO));
            assert!(out.iter().all(|sample| *sample == 0.5));
        }
        assert_eq!(queue.position(None).submitted, Duration::ZERO);
        out.fill(0.0);
        slot.render(&mut out, 1.0, now, Some(Duration::ZERO));
        // partway through a block
        assert_eq!(out[2 * 29], 0.5);
        assert_eq!(queue.position(None).submitted, Duration::from_millis(70));
        assert_eq!(slot.fade.as_ref().unwrap().elapsed, 70);
        // a steady level is all bass: before the middle only the old song's
        // is heard, after it only the new one's
        let mut heard = Vec::new();
        for _ in 0..4 {
            out.fill(0.0);
            slot.render(&mut out, 1.0, now, Some(Duration::ZERO));
            heard.extend(out.iter().step_by(2).copied());
        }
        let at = |elapsed: usize| heard[elapsed - 70];
        let angle = |elapsed: f32| elapsed / 400.0 * std::f32::consts::FRAC_PI_2;
        assert!((at(140) - 0.5 * angle(140.0).cos()).abs() < 0.02, "{}", at(140));
        assert!((at(300) - 0.5 * angle(300.0).sin()).abs() < 0.02, "{}", at(300));
        assert!(slot.fade.as_ref().unwrap().done);
    }

    /// two files mixed from start to end as the player would, but for the device
    #[test]
    fn a_mix_keeps_the_beat() {
        use crate::{
            analysis::SharedAnalysis, automix::Automix, dsp::SharedDsp,
            file_playback::{LocalTrackSource, PlaybackMedia, Start}, spectrum::SharedSpectrum,
        };
        const RATE: u32 = 48_000;
        const SECONDS: f64 = 40.0;
        let directory = tempfile::tempdir().unwrap();
        // a drum on every beat, and at 120 BPM and up no other sound
        let drums = |name: &str, bpm: f64, first: f64| {
            let path = directory.path().join(name);
            let spec = hound::WavSpec {
                channels: 2, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int,
            };
            let mut wav = hound::WavWriter::create(&path, spec).unwrap();
            for frame in 0..(SECONDS * f64::from(RATE)) as usize {
                let at = frame as f64 / f64::from(RATE);
                let since = (at - first).rem_euclid(60.0 / bpm);
                let drum = if at < first { 0.0 } else { (-since * 40.0).exp() * (std::f64::consts::TAU * 400.0 * since).sin() };
                let sample = (drum * 0.4 * f64::from(i16::MAX)) as i16;
                wav.write_sample(sample).unwrap();
                wav.write_sample(sample).unwrap();
            }
            wav.finalize().unwrap();
            path
        };
        let open = |path: &std::path::Path, start: Option<Start>, after: Duration| {
            let opened = PlaybackMedia::File(path.to_owned()).open(MediaCancellation::default()).unwrap();
            let off = || Arc::new(super::AtomicBool::new(false));
            let mut source = LocalTrackSource::new(
                opened.decoder, SharedSpectrum::new(), RATE, start.map_or(Duration::ZERO, |start| start.from),
                SharedDsp::new(), 1.0, off(), off(), off(), None, start,
            );
            let mut skipped = vec![PcmFrame::default(); (after.as_secs_f64() * f64::from(RATE)) as usize];
            source.read(&mut skipped);
            let queue = Arc::new(RenderQueue::new(RATE, RATE as usize / 8, after));
            let producer = Arc::clone(&queue);
            let worker = std::thread::spawn(move || producer.produce(|out| source.read(out), || None));
            OutputSource { queue, worker: Some(worker), cancellation: MediaCancellation::default() }
        };

        let old = drums("old.wav", 126.0, 0.30);
        let new = drums("new.wav", 131.0, 1.77);
        let playing = SharedAnalysis::default();
        playing.set_wanted(false, true);
        let song = playing.begin((SECONDS * 1000.0) as u64);
        playing.analyse_file(song, old.clone());
        let automix = Automix::default();
        automix.set_wanted(true);
        let name = new.to_string_lossy().into_owned();
        automix.listen(&name, &PlaybackMedia::File(new.clone()), &MediaCancellation::default());
        while !playing.snapshot().tempo_complete {
            std::thread::sleep(Duration::from_millis(5));
        }

        let position = 25.1;
        let entry = automix.entry(&name, &playing, position, 1.0).unwrap();
        let meeting = entry.beats.expect("the two are close enough to meet");
        let hold = Duration::from_secs(8);
        let start = Start { from: entry.from, rate: entry.rate, hold };
        let mut slot = Slot {
            source: Some(open(&old, None, Duration::from_secs_f64(position))),
            mixing: vec![0.0; 4_096], fade: None, paused: false,
        };
        let incoming = open(&new, Some(start), Duration::ZERO);
        std::thread::sleep(Duration::from_millis(100));
        drop(slot.crossfade(incoming, 8 * u64::from(RATE), Some((meeting, RATE))));
        let mut heard = Vec::new();
        for _ in 0..(9.5 * f64::from(RATE)) as usize / 512 {
            let mut out = [0.0_f32; 1_024];
            for queue in [slot.source.as_ref(), slot.fade.as_ref().filter(|fade| !fade.done).map(|fade| &fade.source)]
                .into_iter().flatten().map(|source| &source.queue)
            {
                // a device would not wait, but nor would it ask this fast
                while queue.buffered() < 512 {
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
            slot.render(&mut out, 1.0, Instant::now(), None);
            heard.extend(out.iter().step_by(2).copied());
        }

        // every drum heard, of either song, is on the old song's beat
        let mut quiet = 0;
        let mut drums = Vec::new();
        for (frame, sample) in heard.iter().enumerate() {
            if sample.abs() < 0.03 {
                quiet += 1;
            } else {
                if quiet > RATE as usize / 20 {
                    drums.push(frame as f64 / f64::from(RATE));
                }
                quiet = 0;
            }
        }
        assert!(drums.len() >= 16, "{drums:?}");
        let period = 60.0 / 126.0;
        for drum in drums.iter().filter(|&&drum| drum < 8.0) {
            let off = (position + drum - 0.30 + period / 2.0).rem_euclid(period) - period / 2.0;
            assert!(off.abs() < 0.025, "{:.0} ms off at {drum}: {drums:?}", off * 1000.0);
        }
    }

    #[test]
    fn a_bass_cut_takes_the_bass_alone() {
        let rate = 48_000;
        let loud = |frequency: f32, cut: f32| {
            let mut filter = BassCut::new(rate);
            (0..rate).map(|frame| {
                let sample = (std::f32::consts::TAU * frequency * frame as f32 / rate as f32).sin();
                let [left, _] = filter.process([sample; 2], cut);
                if frame > rate / 2 { left.abs() } else { 0.0 }
            }).fold(0.0, f32::max)
        };
        assert!(loud(50.0, 1.0) < 0.15, "{}", loud(50.0, 1.0));
        assert!(loud(2_000.0, 1.0) > 0.95, "{}", loud(2_000.0, 1.0));
        assert!((loud(50.0, 0.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn installing_a_song_ends_a_crossfade() {
        let mut slot = Slot { source: Some(steady(1.0, 1_024)), mixing: Vec::new(), fade: None, paused: false };
        drop(slot.crossfade(steady(0.5, 1_024), 1_000, None));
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
