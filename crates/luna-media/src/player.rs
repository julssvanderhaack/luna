//! CLP-05 to 08: playing the clip of a song. A [`Worker`], run on a thread
//! of its own, opens the samples ([`Source`]: `ffmpeg` in the program, a
//! plain buffer in the tests), fills the [`Ring`] and opens the sound output
//! ([`Device`]: the system's in the program, see `sound`; a [`Recorder`] in
//! the tests). The output takes its samples with [`Shared::fill`], which
//! never waits. The window keeps a [`Clip`]: it asks it how things are,
//! pauses it and stops it, and none of that ever waits either.

use crate::clip::{self, ClipError, Decoder, Plan, Ring, State};
use crate::Cancel;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::Thread;
use std::time::Duration;

/// What opens the samples of the clip, on the worker's thread; it may take
/// long (a song on a slow network) and should give up when the [`Cancel`]
/// is called.
pub type Source = Box<dyn FnOnce(&Cancel) -> Result<Decoder, ClipError> + Send>;

/// What opens the sound output at a rate, on the worker's thread, and
/// hands it the [`Shared`] to take samples from. Dropping what it returns
/// closes the output.
pub type Device = Box<dyn FnOnce(u32, Arc<Shared>) -> Result<Box<dyn Output>, String> + Send>;

/// The sound output while it is open.
pub trait Output {
    /// CLP-08: stops the flow without closing it, or starts it again.
    fn pause(&mut self, paused: bool);
}

/// How many frames the worker asks the decoder for at a time.
const BLOCK_FRAMES: usize = 4096;

/// What the window, the worker and the output share. Only atomics: the
/// output's callback runs in real time and must never wait.
pub struct Shared {
    ring: Ring,
    /// Closing (CLP-07): set by the window, seen by everyone.
    stop: Cancel,
    paused: AtomicBool,
    /// Frames handed to the output (CLP-08).
    played: AtomicU64,
    /// The output is open: the player shows (CLP-09).
    opened: AtomicBool,
    /// Everything the clip has was decoded.
    decoded: AtomicBool,
    /// CLP-10: no clip; the player stays hidden.
    failed: AtomicBool,
    /// CLP-07: the block faded to silence has been handed out.
    faded: AtomicBool,
    /// The plan and the rate, once the decoder knows them.
    plan: OnceLock<(Plan, u32)>,
    /// The worker's thread, woken to see a pause or a stop at once.
    worker: OnceLock<Thread>,
}

impl Shared {
    fn new(capacity: usize) -> Shared {
        Shared {
            ring: Ring::new(capacity),
            stop: Cancel::new(),
            paused: AtomicBool::new(false),
            played: AtomicU64::new(0),
            opened: AtomicBool::new(false),
            decoded: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            faded: AtomicBool::new(false),
            plan: OnceLock::new(),
            worker: OnceLock::new(),
        }
    }

    fn wake(&self) {
        if let Some(t) = self.worker.get() {
            t.unpark();
        }
    }

    /// Played to the end: all decoded and nothing left to hand out.
    fn finished(&self) -> bool {
        self.decoded.load(Ordering::Acquire) && self.ring.is_empty()
    }

    /// The output's callback: fills `out`, interleaved with `channels`
    /// channels, from the ring (which holds stereo). The first two channels
    /// get left and right, the others silence; a single one gets both mixed.
    /// What is missing is silence. Paused, nothing is taken. Closing, the
    /// one block left is faded to silence (CLP-07), and the rest are silent.
    pub fn fill(&self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let closing = self.stop.cancelled();
        if (closing && self.faded.load(Ordering::Acquire)) || (!closing && self.paused.load(Ordering::Acquire)) {
            out.fill(0.0);
            return;
        }
        let frames = out.len() / channels;
        let mut stereo = [0.0f32; 512];
        let mut done = 0;
        while done < frames {
            let want = (frames - done).min(stereo.len() / 2);
            let got = self.ring.read(&mut stereo[..want * 2]) / 2;
            for (i, lr) in stereo[..got * 2].as_chunks::<2>().0.iter().enumerate() {
                let frame = &mut out[(done + i) * channels..(done + i + 1) * channels];
                if channels == 1 {
                    frame[0] = (lr[0] + lr[1]) / 2.0;
                } else {
                    frame[0] = lr[0];
                    frame[1] = lr[1];
                    frame[2..].fill(0.0);
                }
            }
            done += got;
            if got < want {
                break;
            }
        }
        out[done * channels..].fill(0.0);
        self.played.fetch_add(done as u64, Ordering::AcqRel);
        if closing {
            fade_out(&mut out[..frames * channels], channels);
            self.faded.store(true, Ordering::Release);
        }
    }
}

/// CLP-07 for any number of channels: a straight ramp down to silence over
/// the block.
fn fade_out(block: &mut [f32], channels: usize) {
    let frames = block.len() / channels;
    for (i, frame) in block.chunks_exact_mut(channels).enumerate() {
        let g = 1.0 - (i + 1) as f32 / frames as f32;
        frame.iter_mut().for_each(|s| *s *= g);
    }
}

/// What the window sees of a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// Still opening the song or the output: nothing shown yet (CLP-09).
    Opening,
    /// CLP-10: no clip, and no message.
    Failed,
    /// Sounding, paused or played to the end, where it is in the clip
    /// (CLP-08) and which part of the song it is.
    Sounding { state: State, position: f64, plan: Plan },
}

impl Status {
    /// CLP-06: how often the window asks: every 100 ms until it opens, every
    /// 250 ms while it sounds, and otherwise not at all.
    pub fn poll_ms(&self) -> Option<u64> {
        match self {
            Status::Opening => Some(clip::POLL_OPENING_MS),
            Status::Sounding { state: State::Playing, .. } => Some(clip::POLL_PLAYING_MS),
            _ => None,
        }
    }
}

/// The window's handle on a clip. Dropping it stops the clip, without
/// waiting.
pub struct Clip {
    shared: Arc<Shared>,
}

impl Clip {
    /// A clip and the worker that plays it, to be run on a thread of its
    /// own. `wake` is called when the clip opens or fails, so that the
    /// window draws again.
    pub fn new(source: Source, device: Device, wake: Box<dyn Fn() + Send>) -> (Clip, Worker) {
        Clip::with_capacity(source, device, wake, clip::RING_SAMPLES)
    }

    /// The same with a smaller ring: what the tests use.
    pub fn with_capacity(source: Source, device: Device, wake: Box<dyn Fn() + Send>, capacity: usize) -> (Clip, Worker) {
        let shared = Arc::new(Shared::new(capacity));
        let worker = Worker {
            shared: shared.clone(),
            source,
            device,
            wake,
        };
        (Clip { shared }, worker)
    }

    /// What the output takes its samples from (the tests play the device).
    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// CLP-07: closes it, never waiting: the output fades its last block
    /// and the worker closes it on its own thread. A clip still opening is
    /// dropped before it makes a sound.
    pub fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.wake();
    }

    /// CLP-08: P. Pauses or goes on; before it opens and after it ends it
    /// does nothing and says so (after the end the window starts it again).
    pub fn toggle(&self) -> bool {
        let s = &self.shared;
        if !s.opened.load(Ordering::Acquire) || s.finished() || s.stop.cancelled() {
            return false;
        }
        s.paused.fetch_xor(true, Ordering::AcqRel);
        s.wake();
        true
    }

    pub fn status(&self) -> Status {
        let s = &self.shared;
        if s.failed.load(Ordering::Acquire) {
            return Status::Failed;
        }
        match (s.opened.load(Ordering::Acquire), s.plan.get()) {
            (true, Some(&(plan, rate))) => {
                let state = if s.finished() {
                    State::Finished
                } else if s.paused.load(Ordering::Acquire) {
                    State::Paused
                } else {
                    State::Playing
                };
                // Finished, the bar is full (as Luna 1.5.1 shows it).
                let position = if state == State::Finished {
                    plan.length
                } else {
                    clip::position(s.played.load(Ordering::Acquire), rate, plan.length)
                };
                Status::Sounding { state, position, plan }
            }
            _ => Status::Opening,
        }
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The thread's part: decodes, fills the ring and keeps the output open
/// while there is something to play. When it returns, nothing is left: no
/// decoder, no output (CLP-05).
pub struct Worker {
    shared: Arc<Shared>,
    source: Source,
    device: Device,
    wake: Box<dyn Fn() + Send>,
}

impl Worker {
    pub fn run(self) {
        let Worker { shared, source, device, wake } = self;
        let _ = shared.worker.set(std::thread::current());
        let fail = || {
            shared.failed.store(true, Ordering::Release);
            wake();
        };
        let mut decoder = match source(&shared.stop) {
            Ok(d) => d,
            Err(_) => return fail(),
        };
        if shared.stop.cancelled() {
            return; // late for a preview that moved on
        }
        let _ = shared.plan.set((decoder.plan, decoder.rate));
        let mut pending = Pending::default();
        pending.fill(&shared, &mut decoder);
        if shared.stop.cancelled() {
            return;
        }
        if shared.finished() {
            return fail(); // not one sample: what ffmpeg said is not read (CLP-10)
        }
        let mut output = match device(decoder.rate, shared.clone()) {
            Ok(o) => o,
            Err(_) => return fail(),
        };
        shared.opened.store(true, Ordering::Release);
        wake();
        let nap = Duration::from_millis(clip::nap_ms(shared.ring.capacity(), decoder.rate));
        let mut paused = false;
        loop {
            if shared.stop.cancelled() {
                // CLP-07: the output fades its last block; wait for it a
                // little, then close.
                for _ in 0..clip::CLOSE_WAITS {
                    if shared.faded.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(clip::CLOSE_WAIT_MS));
                }
                break;
            }
            let now = shared.paused.load(Ordering::Acquire);
            if now != paused {
                output.pause(now);
                paused = now;
            }
            pending.fill(&shared, &mut decoder);
            if shared.finished() {
                break;
            }
            // CLP-05: the ring is (nearly) full or the song is all in it.
            std::thread::park_timeout(nap);
        }
        drop(output);
        drop(decoder);
    }
}

/// Samples read from the decoder that did not fit in the ring yet.
#[derive(Default)]
struct Pending {
    samples: Vec<f32>,
    at: usize,
}

impl Pending {
    /// CLP-05: decodes until less than a quarter of the ring is free, or
    /// until the clip is all decoded.
    fn fill(&mut self, shared: &Shared, decoder: &mut Decoder) {
        loop {
            if shared.stop.cancelled() {
                return;
            }
            if self.at < self.samples.len() {
                self.at += shared.ring.write(&self.samples[self.at..]);
                if self.at < self.samples.len() {
                    return; // the ring is full
                }
            }
            if shared.decoded.load(Ordering::Acquire) || shared.ring.nearly_full() {
                return;
            }
            self.samples.clear();
            self.at = 0;
            if decoder.read(&mut self.samples, BLOCK_FRAMES) == 0 {
                shared.decoded.store(true, Ordering::Release);
                return;
            }
        }
    }
}

/// The song itself: `ffprobe` says what it holds and `ffmpeg` decodes the
/// clip (CLP-02, CLP-03). Without them there is no clip (CLP-10).
pub fn song(path: std::path::PathBuf) -> Source {
    Box::new(move |cancel| {
        let probe = crate::av::probe(&path, cancel).ok_or(ClipError::UnknownFormat)?;
        Decoder::open(&path, &probe)
    })
}

/// A stand-in for the sound output that makes no sound: it records what
/// happens to it, and whoever holds it takes the samples as an output
/// would ([`Recorder::pull`]). The tests use it; so does the window in its
/// tests.
#[derive(Clone, Default)]
pub struct Recorder {
    inner: Arc<Mutex<Recorded>>,
}

#[derive(Default)]
struct Recorded {
    shared: Option<Arc<Shared>>,
    /// «open 44100», «pause», «go on», «close».
    events: Vec<String>,
    samples: Vec<f32>,
}

/// The output a [`Recorder`] opens.
struct RecorderOutput(Recorder);

impl Output for RecorderOutput {
    fn pause(&mut self, paused: bool) {
        self.0.log(if paused { "pause" } else { "go on" });
    }
}

impl Drop for RecorderOutput {
    fn drop(&mut self) {
        self.0.log("close");
    }
}

impl Recorder {
    fn log(&self, event: &str) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).events.push(event.to_string());
    }

    /// The [`Device`] that opens this recorder.
    pub fn device(&self) -> Device {
        let me = self.clone();
        Box::new(move |rate, shared| {
            {
                let mut r = me.inner.lock().unwrap_or_else(|e| e.into_inner());
                r.shared = Some(shared);
                r.events.push(format!("open {rate}"));
            }
            Ok(Box::new(RecorderOutput(me)))
        })
    }

    /// What happened to it so far.
    pub fn events(&self) -> Vec<String> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).events.clone()
    }

    /// Everything it was handed, interleaved.
    pub fn samples(&self) -> Vec<f32> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).samples.clone()
    }

    /// Takes one block of `frames` frames with `channels` channels, as the
    /// output's callback would; returns it. Nothing before it opened.
    pub fn pull(&self, frames: usize, channels: usize) -> Vec<f32> {
        let shared = self.inner.lock().unwrap_or_else(|e| e.into_inner()).shared.clone();
        let Some(shared) = shared else { return Vec::new() };
        let mut block = vec![0.0f32; frames * channels];
        shared.fill(&mut block, channels);
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).samples.extend_from_slice(&block);
        block
    }
}

/// A [`Source`] of `seconds` of a constant `level` in stereo at `rate`, as
/// if decoded from the start of a song of that length: what the tests
/// play instead of a song.
pub fn constant_source(seconds: f64, rate: u32, level: f32) -> Source {
    Box::new(move |_| {
        let plan = clip::plan(Some(seconds));
        let frames = (seconds * f64::from(rate)) as usize;
        let raw: Vec<u8> = std::iter::repeat_n(level, frames * 2).flat_map(f32::to_ne_bytes).collect();
        Ok(Decoder::from_reader(Box::new(std::io::Cursor::new(raw)), plan, rate))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Waits (a little, never long) until `ok` is true.
    fn until(what: &str, ok: impl Fn() -> bool) {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(10), "waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn start(source: Source, rec: &Recorder, capacity: usize) -> (Clip, std::thread::JoinHandle<()>) {
        let (clip, worker) = Clip::with_capacity(source, rec.device(), Box::new(|| {}), capacity);
        (clip, std::thread::spawn(move || worker.run()))
    }

    #[test]
    fn clp_05_plays_through_and_leaves_nothing_open() {
        // Two seconds at 100 Hz: 200 frames, faded in over 25 and out over 50.
        let rec = Recorder::default();
        // A ring that holds all of it: the output never runs dry.
        let (clip, worker) = start(constant_source(2.0, 100, 1.0), &rec, 512);
        until("the output", || matches!(clip.status(), Status::Sounding { .. }));
        assert_eq!(rec.events(), ["open 100"]);
        let Status::Sounding { state, position, plan } = clip.status() else {
            unreachable!()
        };
        assert_eq!((state, position, plan), (State::Playing, 0.0, Plan { start: 0.0, length: 2.0 }));
        assert_eq!(clip.status().poll_ms(), Some(250));
        for _ in 0..20 {
            rec.pull(10, 2);
        }
        // The worker naps between fills; it sees the end when it wakes.
        clip.shared.wake();
        until("the end", || matches!(clip.status(), Status::Sounding { state: State::Finished, .. }));
        worker.join().unwrap();
        // CLP-05: the output was closed by the worker when the clip ended.
        assert_eq!(rec.events(), ["open 100", "close"]);
        let all = rec.samples();
        let frames: Vec<f32> = all.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        // The fade in and the full level in the middle, then the fade out.
        assert_eq!(frames[0], 0.0);
        assert!((frames[10] - 0.4).abs() < 1e-6);
        assert_eq!(frames[100], 1.0);
        assert!((frames[175] - 0.5).abs() < 1e-6);
        // CLP-08: at the end the bar is full; P does nothing (the window
        // starts it again) and nobody asks any more.
        let Status::Sounding { position, .. } = clip.status() else { unreachable!() };
        assert_eq!(position, 2.0);
        assert!(!clip.toggle());
        assert_eq!(clip.status().poll_ms(), None);
    }

    #[test]
    fn clp_08_pause_and_position() {
        let rec = Recorder::default();
        let (clip, worker) = start(constant_source(10.0, 100, 0.5), &rec, 256);
        until("the output", || matches!(clip.status(), Status::Sounding { .. }));
        rec.pull(50, 2);
        let Status::Sounding { position, .. } = clip.status() else { unreachable!() };
        assert_eq!(position, 0.5); // 50 frames at 100 Hz
        assert!(clip.toggle());
        until("the pause", || rec.events().contains(&"pause".to_string()));
        assert!(matches!(clip.status(), Status::Sounding { state: State::Paused, .. }));
        assert_eq!(clip.status().poll_ms(), None);
        // Paused, the output gets silence and the clip does not move on.
        assert!(rec.pull(30, 2).iter().all(|s| *s == 0.0));
        let Status::Sounding { position, .. } = clip.status() else { unreachable!() };
        assert_eq!(position, 0.5);
        assert!(clip.toggle());
        until("going on", || rec.events().contains(&"go on".to_string()));
        assert_eq!(rec.pull(1, 2), [0.5, 0.5]);
        drop(clip);
        worker.join().unwrap();
        assert_eq!(rec.events().last().map(String::as_str), Some("close"));
    }

    #[test]
    fn clp_07_stopping_fades_the_last_block_and_closes() {
        let rec = Recorder::default();
        let (clip, worker) = start(constant_source(10.0, 1000, 1.0), &rec, 4096);
        until("the output", || matches!(clip.status(), Status::Sounding { .. }));
        rec.pull(500, 2); // past the fade in
        let t = Instant::now();
        clip.stop();
        assert!(t.elapsed() < Duration::from_millis(5), "stopping never waits");
        // The callback's next block goes down to silence, then all is silent.
        let last = rec.pull(4, 2);
        assert_eq!(last, [0.75, 0.75, 0.5, 0.5, 0.25, 0.25, 0.0, 0.0]);
        assert!(rec.pull(8, 2).iter().all(|s| *s == 0.0));
        worker.join().unwrap();
        assert_eq!(rec.events(), ["open 1000", "close"]);
        assert!(!clip.toggle());
    }

    #[test]
    fn clp_07_a_clip_stopped_while_opening_never_opens_the_output() {
        let rec = Recorder::default();
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let slow = constant_source(5.0, 100, 1.0);
        let source: Source = Box::new(move |cancel| {
            let _ = gate_rx.recv(); // a song on a slow network
            slow(cancel)
        });
        let (clip, worker) = start(source, &rec, 64);
        assert_eq!(clip.status(), Status::Opening);
        assert_eq!(clip.status().poll_ms(), Some(100));
        assert!(!clip.toggle()); // P before it opens: nothing
        drop(clip);
        gate_tx.send(()).unwrap();
        worker.join().unwrap();
        assert!(rec.events().is_empty());
    }

    #[test]
    fn clp_10_a_failure_hides_the_player() {
        let rec = Recorder::default();
        let (clip, worker) = start(Box::new(|_| Err(ClipError::NoAudio)), &rec, 64);
        worker.join().unwrap();
        assert_eq!(clip.status(), Status::Failed);
        assert_eq!(clip.status().poll_ms(), None);
        // A decoder that gives nothing at all (ffmpeg failed) is the same.
        let empty: Source = Box::new(|_| Ok(Decoder::from_reader(Box::new(std::io::empty()), clip::plan(None), 44_100)));
        let (clip, worker) = start(empty, &rec, 64);
        worker.join().unwrap();
        assert_eq!(clip.status(), Status::Failed);
        // And an output that cannot be opened.
        let device: Device = Box::new(|_, _| Err("no device".into()));
        let (clip, worker) = Clip::with_capacity(constant_source(1.0, 100, 1.0), device, Box::new(|| {}), 64);
        worker.run();
        assert_eq!(clip.status(), Status::Failed);
        assert!(rec.events().is_empty());
    }

    #[test]
    fn clp_03_samples_reach_any_number_of_channels() {
        let shared = Shared::new(16);
        shared.ring.write(&[0.2, 0.4, 0.6, 0.8]);
        let mut mono = [9.0f32; 3];
        shared.fill(&mut mono, 1);
        assert!((mono[0] - 0.3).abs() < 1e-6 && (mono[1] - 0.7).abs() < 1e-6);
        assert_eq!(mono[2], 0.0); // the ring ran dry: silence
        shared.ring.write(&[0.2, 0.4]);
        let mut six = [9.0f32; 6];
        shared.fill(&mut six, 6);
        assert_eq!(six, [0.2, 0.4, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(shared.played.load(Ordering::Acquire), 3);
    }

    #[test]
    fn clp_05_the_ring_is_kept_nearly_full_not_more() {
        // A long clip and a small ring: the worker fills it and naps.
        let rec = Recorder::default();
        let (clip, worker) = start(constant_source(60.0, 1000, 1.0), &rec, 1024);
        until("the output", || matches!(clip.status(), Status::Sounding { .. }));
        assert!(clip.shared.ring.nearly_full());
        assert!(!clip.shared.decoded.load(Ordering::Acquire));
        clip.stop();
        rec.pull(16, 2);
        worker.join().unwrap();
    }
}
