//! The 30 seconds of a song the preview plays (CLP-01 to 10): which part,
//! how it is decoded and shaped, and what the player says. Nothing here
//! makes a sound: the window takes the samples from a [`Ring`] and hands
//! them to the system's audio.
//!
//! Luna 1.5.1 decoded with FFmpeg's libraries; here the `ffmpeg` program
//! does it ([`decode_command`]) and writes plain samples to a pipe. Without
//! it there is no clip, and the player stays hidden (CLP-10).

use crate::av::Probe;
use crate::i18n::tr;
use crate::run::Cmd;
use luna_core::i18n::Lang;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// CLP-02: how long the clip is, in seconds.
pub const SECONDS: f64 = 30.0;
/// CLP-05: how many samples the ring between decoder and audio holds
/// (about 2.7 s of stereo at 48 kHz).
pub const RING_SAMPLES: usize = 1 << 18;
/// CLP-06: how often the window asks, before the clip opens and after.
pub const POLL_OPENING_MS: u64 = 100;
pub const POLL_PLAYING_MS: u64 = 250;
/// CLP-07: closing waits at most this many times this long for the last
/// block to fade, on a thread of its own.
pub const CLOSE_WAITS: u32 = 12;
pub const CLOSE_WAIT_MS: u64 = 8;

/// CLP-01: only for sound files, and only with `behavior/previewAudio` on.
pub fn wanted(mime: &str, setting: bool) -> bool {
    setting && mime.starts_with("audio/")
}

/// Which part of the song is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Where the clip starts in the song, in seconds.
    pub start: f64,
    pub length: f64,
}

/// CLP-02: the middle 30 seconds of a song longer than 32; all of a
/// shorter one, from its start; 30 seconds when the duration is unknown.
pub fn plan(duration: Option<f64>) -> Plan {
    let d = duration.filter(|d| d.is_finite() && *d > 0.0);
    let start = match d {
        Some(d) if d > SECONDS + 2.0 => d / 2.0 - SECONDS / 2.0,
        _ => 0.0,
    };
    Plan {
        start,
        length: d.map_or(SECONDS, |d| SECONDS.min(d - start)),
    }
}

/// CLP-04: the clip in frames, and how many of them fade in (0.25 s) and
/// out (2 s or a quarter of the clip, whichever is less).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub total: u64,
    pub fade_in: u64,
    pub fade_out: u64,
}

pub fn shape(length: f64, rate: u32) -> Shape {
    let total = (length * f64::from(rate)) as u64;
    Shape {
        total,
        fade_in: (0.25 * f64::from(rate)) as u64,
        fade_out: (2 * u64::from(rate)).min(total / 4),
    }
}

impl Shape {
    /// How loud frame `at` is, 0 to 1: a straight ramp at each end.
    pub fn gain(&self, at: u64) -> f32 {
        let mut g = 1.0f32;
        if at < self.fade_in {
            g = at as f32 / self.fade_in as f32;
        }
        if at + self.fade_out > self.total {
            g = g.min(self.total.saturating_sub(at) as f32 / self.fade_out as f32);
        }
        g
    }

    /// Applies the ramps to stereo samples whose first frame is `first`.
    pub fn apply(&self, first: u64, stereo: &mut [f32]) {
        for (i, frame) in stereo.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let g = self.gain(first + i as u64);
            if g < 1.0 {
                frame[0] *= g;
                frame[1] *= g;
            }
        }
    }
}

/// CLP-05: how long the decoder sleeps when the ring is over three
/// quarters full: half of what the ring holds, between 20 and 1500 ms.
pub fn nap_ms(capacity: usize, rate: u32) -> u64 {
    if rate == 0 {
        return 1500;
    }
    ((500.0 * capacity as f64 / (2.0 * f64::from(rate))) as u64).clamp(20, 1500)
}

/// CLP-08: where the clip is, in seconds: what was handed to the audio,
/// never past the end.
pub fn position(frames_played: u64, rate: u32, length: f64) -> f64 {
    if rate == 0 {
        return 0.0;
    }
    (frames_played as f64 / f64::from(rate)).min(length)
}

/// `m:ss`, rounded to the second.
pub fn clock(seconds: f64) -> String {
    let t = (seconds.max(0.0) + 0.5) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

/// CLP-09: «1:47 · fragmento 1:32–2:02»: where the song is, and where the
/// clip starts and ends in it.
pub fn time_text(position: f64, plan: Plan, lang: Lang) -> String {
    tr(lang, "%1 · fragmento %2–%3")
        .replace("%1", &clock(plan.start + position))
        .replace("%2", &clock(plan.start))
        .replace("%3", &clock(plan.start + plan.length))
}

/// CLP-09: the bar of the player, 0 to 1000.
pub fn bar_value(position: f64, plan: Plan) -> u32 {
    if plan.length <= 0.0 {
        return 0;
    }
    ((position / plan.length).clamp(0.0, 1.0) * 1000.0).round() as u32
}

/// CLP-09: the tooltip of the player.
pub fn range_tip(plan: Plan, lang: Lang) -> String {
    tr(lang, "Fragmento de %1 a %2")
        .replace("%1", &clock(plan.start))
        .replace("%2", &clock(plan.start + plan.length))
}

/// What the player is doing, for the tooltip of its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Playing,
    Paused,
    /// Played to the end: P starts it again.
    Finished,
}

/// CLP-09: «Pausa (P)», «Seguir (P)» or «Escuchar otra vez (P)».
pub fn button_tip(state: State, lang: Lang) -> &'static str {
    tr(
        lang,
        match state {
            State::Playing => "Pausa (P)",
            State::Paused => "Seguir (P)",
            State::Finished => "Escuchar otra vez (P)",
        },
    )
}

/// CLP-09, PRV-07: the line of keys under the preview, with and without a
/// clip playing.
pub fn hint(with_clip: bool, lang: Lang) -> &'static str {
    tr(
        lang,
        if with_clip {
            "P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar"
        } else {
            "←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar"
        },
    )
}

/// CLP-10: why there is no clip. Nothing of this is shown: the player
/// just stays hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    /// «No tiene audio».
    NoAudio,
    /// «Formato de audio desconocido».
    UnknownFormat,
    /// `ffmpeg` is not installed.
    NoDecoder,
    /// What the decoder said.
    Decoder(String),
}

impl ClipError {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            ClipError::NoAudio => tr(lang, "No tiene audio").to_string(),
            ClipError::UnknownFormat => tr(lang, "Formato de audio desconocido").to_string(),
            ClipError::NoDecoder => "ffmpeg".to_string(),
            ClipError::Decoder(e) => e.clone(),
        }
    }
}

/// CLP-03: the command that decodes the clip: from `start`, exactly (given
/// before the input, ffmpeg seeks to the packet before and throws away the
/// samples that are too early), `length` seconds of one audio stream only
/// (`audio` counts the audio streams from 0; no video, so no cover; no
/// subtitles, no data), as stereo 32-bit floats at the rate of the file, to
/// its output.
pub fn decode_command(path: &Path, plan: Plan, audio: usize) -> Cmd {
    let mut c = Cmd::new("ffmpeg").arg("-v").arg("error").arg("-nostdin");
    if plan.start > 0.0 {
        c = c.arg("-ss").arg(format!("{:.3}", plan.start));
    }
    c.arg("-i")
        .path(path)
        .arg("-t")
        .arg(format!("{:.3}", plan.length))
        .arg("-map")
        .arg(format!("0:a:{audio}"))
        .arg("-vn")
        .arg("-sn")
        .arg("-dn")
        .arg("-ac")
        .arg("2")
        .arg("-f")
        .arg(if cfg!(target_endian = "big") { "f32be" } else { "f32le" })
        .arg("-")
}

/// What is known of a song before it is decoded: its plan, its rate and
/// which of its audio streams is played (counted from 0). A file with no
/// sound in it has no clip.
pub fn prepare(probe: &Probe) -> Result<(Plan, u32, usize), ClipError> {
    let audios = probe.audios();
    // CLP-03: the best stream is the one with most channels, the first of
    // them when several have as many. It is named to ffmpeg, so that the
    // rate known here is that of the stream it decodes.
    let most = audios.iter().map(|a| a.channels).max().ok_or(ClipError::NoAudio)?;
    let index = audios.iter().position(|a| a.channels == most).unwrap_or(0);
    let best = audios[index];
    if best.sample_rate == 0 {
        return Err(ClipError::UnknownFormat);
    }
    let duration = if probe.duration > 0.0 { probe.duration } else { best.duration };
    Ok((plan((duration > 0.0).then_some(duration)), best.sample_rate, index))
}

/// The clip being decoded: stereo samples, already faded in and out, read
/// a block at a time by the thread that fills the [`Ring`].
pub struct Decoder {
    child: Option<std::process::Child>,
    input: Box<dyn Read + Send>,
    shape: Shape,
    /// Frames handed out so far.
    frame: u64,
    /// Bytes of a frame cut in two by the end of a read.
    rest: Vec<u8>,
    pub plan: Plan,
    pub rate: u32,
}

impl Decoder {
    /// Starts `ffmpeg` on the file.
    pub fn open(path: &Path, probe: &Probe) -> Result<Decoder, ClipError> {
        let (plan, rate, audio) = prepare(probe)?;
        let mut cmd = decode_command(path, plan, audio).command();
        // Its complaints are not read: nothing must be able to block it.
        cmd.stderr(std::process::Stdio::null());
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ClipError::NoDecoder,
            _ => ClipError::Decoder(e.to_string()),
        })?;
        let out = child.stdout.take().ok_or_else(|| ClipError::Decoder("no output".into()))?;
        let mut d = Decoder::from_reader(Box::new(out), plan, rate);
        d.child = Some(child);
        Ok(d)
    }

    /// The same over any source of samples: what the tests use.
    pub fn from_reader(input: Box<dyn Read + Send>, plan: Plan, rate: u32) -> Decoder {
        Decoder {
            child: None,
            input,
            shape: shape(plan.length, rate),
            frame: 0,
            rest: Vec::new(),
            plan,
            rate,
        }
    }

    /// Up to `max_frames` more frames, appended to `out` as left, right.
    /// Returns how many; 0 means the clip is over.
    pub fn read(&mut self, out: &mut Vec<f32>, max_frames: usize) -> usize {
        let left = self.shape.total.saturating_sub(self.frame);
        let want = (max_frames as u64).min(left) as usize;
        if want == 0 {
            return 0;
        }
        let mut bytes = std::mem::take(&mut self.rest);
        let need = want * 8;
        let mut buf = [0u8; 16 * 1024];
        while bytes.len() < need {
            let n = (need - bytes.len()).min(buf.len());
            match self.input.read(&mut buf[..n]) {
                Ok(0) | Err(_) => break,
                Ok(n) => bytes.extend_from_slice(&buf[..n]),
            }
        }
        let frames = bytes.len() / 8;
        self.rest = bytes.split_off(frames * 8);
        let first = out.len();
        out.extend(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)));
        self.shape.apply(self.frame, &mut out[first..]);
        self.frame += frames as u64;
        frames
    }

    /// Have all the frames of the clip been handed out?
    pub fn finished(&self) -> bool {
        self.frame >= self.shape.total
    }
}

impl Drop for Decoder {
    /// CLP-05: when the clip ends nothing is left running.
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// CLP-05: the queue between the thread that decodes and the one that
/// plays, with no lock for either to wait on: one writes, one reads.
pub struct Ring {
    buf: Vec<AtomicU32>,
    /// Samples ever written and ever read; their difference is what waits.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl Ring {
    /// `capacity` is rounded up to a power of two.
    pub fn new(capacity: usize) -> Ring {
        let cap = capacity.max(2).next_power_of_two();
        Ring {
            buf: (0..cap).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Samples waiting to be played.
    pub fn len(&self) -> usize {
        self.written.load(Ordering::Acquire).wrapping_sub(self.read.load(Ordering::Acquire))
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn space(&self) -> usize {
        self.capacity() - self.len()
    }

    /// CLP-05: is less than a quarter free? Then the decoder sleeps.
    pub fn nearly_full(&self) -> bool {
        self.space() < self.capacity() / 4
    }

    /// Puts in as many samples as fit and says how many. Only the decoding
    /// thread calls this.
    pub fn write(&self, samples: &[f32]) -> usize {
        let n = samples.len().min(self.space());
        let at = self.written.load(Ordering::Relaxed);
        let mask = self.capacity() - 1;
        for (i, s) in samples[..n].iter().enumerate() {
            self.buf[at.wrapping_add(i) & mask].store(s.to_bits(), Ordering::Relaxed);
        }
        self.written.store(at.wrapping_add(n), Ordering::Release);
        n
    }

    /// Takes out as many samples as there are, up to `out.len()`, and says
    /// how many. Only the audio callback calls this; it never waits.
    pub fn read(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(self.len());
        let at = self.read.load(Ordering::Relaxed);
        let mask = self.capacity() - 1;
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = f32::from_bits(self.buf[at.wrapping_add(i) & mask].load(Ordering::Relaxed));
        }
        self.read.store(at.wrapping_add(n), Ordering::Release);
        n
    }
}

/// CLP-07: the last block before closing, ramped down to silence so that
/// stopping does not click.
pub fn fade_to_silence(stereo: &mut [f32]) {
    let frames = stereo.len() / 2;
    for (i, frame) in stereo.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let g = 1.0 - (i + 1) as f32 / frames as f32;
        frame[0] *= g;
        frame[1] *= g;
    }
}

/// CLP-03: when the output does not take the file's rate, the clip is
/// played at the output's own: each block of the output is made from the
/// stereo frames of the file around it, joined by a straight line. It pulls
/// from the file exactly as many frames as it passes, so the bar and the
/// fades see the file's rate.
pub struct Resampler {
    /// The file's rate and the output's: a file frame is `to` steps, an
    /// output frame `from` (whole numbers, so no frame is lost between
    /// blocks).
    from: u64,
    to: u64,
    /// Where between `prev` and `next` the next output frame falls, in
    /// those steps (below `to`).
    at: u64,
    prev: [f32; 2],
    next: [f32; 2],
    input: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        Resampler {
            from: u64::from(from.max(1)),
            to: u64::from(to.max(1)),
            at: 0,
            prev: [0.0; 2],
            next: [0.0; 2],
            // Enough for the blocks outputs ask for, so the sound thread
            // does not allocate.
            input: Vec::with_capacity(32 * 1024),
        }
    }

    /// Fills `out` (`channels` interleaved; mono gets the mean, the clip
    /// goes to the first two, the others are silent), taking stereo file
    /// frames from `pull`, which fills what it is given.
    pub fn fill(&mut self, out: &mut [f32], channels: usize, pull: impl FnOnce(&mut [f32])) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let need = ((self.at + frames as u64 * self.from) / self.to) as usize;
        self.input.clear();
        self.input.resize(need * 2, 0.0);
        pull(&mut self.input);
        let mut taken = 0;
        for frame in out.chunks_exact_mut(channels) {
            let t = (self.at as f64 / self.to as f64) as f32;
            let l = self.prev[0] + (self.next[0] - self.prev[0]) * t;
            let r = self.prev[1] + (self.next[1] - self.prev[1]) * t;
            if channels == 1 {
                frame[0] = (l + r) / 2.0;
            } else {
                frame[0] = l;
                frame[1] = r;
                frame[2..].fill(0.0);
            }
            self.at += self.from;
            while self.at >= self.to {
                self.at -= self.to;
                self.prev = self.next;
                if let Some(lr) = self.input.get(taken * 2..taken * 2 + 2) {
                    self.next = [lr[0], lr[1]];
                }
                taken += 1;
            }
        }
        out[frames * channels..].fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::av::{Stream, StreamKind};

    #[test]
    fn clp_01_only_sound_and_only_when_set() {
        assert!(wanted("audio/mpeg", true));
        assert!(wanted("audio/x-vorbis+ogg", true));
        assert!(!wanted("audio/mpeg", false));
        assert!(!wanted("video/mp4", true));
    }

    #[test]
    fn clp_02_which_part() {
        // A song of 3:20: the 30 seconds around its middle.
        assert_eq!(plan(Some(200.0)), Plan { start: 85.0, length: 30.0 });
        // Just over 32 s.
        assert_eq!(plan(Some(33.0)), Plan { start: 1.5, length: 30.0 });
        // 32 s exactly is not «more than S + 2»: from the start.
        assert_eq!(plan(Some(32.0)), Plan { start: 0.0, length: 30.0 });
        assert_eq!(plan(Some(31.0)), Plan { start: 0.0, length: 30.0 });
        // Shorter than the clip: all of it.
        assert_eq!(plan(Some(12.5)), Plan { start: 0.0, length: 12.5 });
        // Unknown duration.
        assert_eq!(plan(None), Plan { start: 0.0, length: 30.0 });
        assert_eq!(plan(Some(0.0)), Plan { start: 0.0, length: 30.0 });
    }

    #[test]
    fn clp_03_how_it_is_decoded() {
        let c = decode_command(Path::new("/m/una canción.flac"), plan(Some(200.0)), 1);
        assert_eq!(c.program, "ffmpeg");
        let sample = if cfg!(target_endian = "big") { "f32be" } else { "f32le" };
        assert_eq!(
            c.args_lossy(),
            [
                "-v",
                "error",
                "-nostdin",
                "-ss",
                "85.000",
                "-i",
                "/m/una canción.flac",
                "-t",
                "30.000",
                "-map",
                "0:a:1",
                "-vn",
                "-sn",
                "-dn",
                "-ac",
                "2",
                "-f",
                sample,
                "-"
            ]
        );
        // From the start there is nothing to skip; and no `-ar`: the rate
        // stays that of the file.
        let short = decode_command(Path::new("a.ogg"), plan(Some(10.0)), 0);
        assert!(!short.args_lossy().contains(&"-ss".to_string()));
        assert!(!short.args_lossy().contains(&"-ar".to_string()));
        assert!(short.args_lossy().contains(&"10.000".to_string()));
    }

    /// CLP-03: from 44.1 kHz to 48 kHz and back, in blocks of any size:
    /// as many file frames are pulled as the time played, a steady sound
    /// stays steady, and a ramp stays a ramp.
    #[test]
    fn clp_03_resampling_when_the_output_wants_another_rate() {
        let mut up = Resampler::new(44_100, 48_000);
        let (mut pulled, mut made, mut next) = (0usize, Vec::new(), 0usize);
        for block in [480, 1024, 7, 333, 4096, 2060] {
            let mut out = vec![9.0; block * 2];
            up.fill(&mut out, 2, |input| {
                for lr in input.as_chunks_mut::<2>().0 {
                    let v = next as f32;
                    lr.copy_from_slice(&[v, -v]);
                    next += 1;
                }
                pulled += input.len() / 2;
            });
            made.extend_from_slice(&out);
        }
        let played = made.len() / 2;
        let expected = played as f64 * 44_100.0 / 48_000.0;
        assert!((pulled as f64 - expected).abs() < 1.0, "{pulled} pulled for {expected}");
        // A ramp: once started (two frames from the silence before the
        // first), each step is 44100/48000 of one.
        let left: Vec<f32> = made.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        for w in left[3..].windows(2) {
            assert!((w[1] - w[0] - 0.91875).abs() < 1e-3, "{w:?}");
        }
        assert!(made.as_chunks::<2>().0.iter().all(|f| f[0] == -f[1]));
        // Down, to mono and to four channels: a steady sound stays it.
        for channels in [1, 4] {
            let mut down = Resampler::new(96_000, 44_100);
            let mut out = vec![0.0; 1000 * channels];
            for _ in 0..3 {
                down.fill(&mut out, channels, |input| input.fill(0.5));
            }
            for frame in out.chunks_exact(channels) {
                assert!((frame[0] - 0.5).abs() < 1e-6, "{frame:?}");
                assert!(frame[2.min(channels)..].iter().all(|s| *s == 0.0));
            }
        }
    }

    fn audio(channels: u32, rate: u32) -> Stream {
        Stream {
            kind: StreamKind::Audio,
            channels,
            sample_rate: rate,
            ..Stream::default()
        }
    }

    #[test]
    fn clp_03_best_stream_and_clp_10_errors() {
        let mut p = Probe {
            duration: 200.0,
            streams: vec![audio(2, 44_100), audio(6, 48_000), audio(6, 96_000)],
            ..Probe::default()
        };
        // Most channels; of two with as many, the first.
        assert_eq!(prepare(&p), Ok((Plan { start: 85.0, length: 30.0 }, 48_000, 1)));
        p.streams = vec![Stream {
            kind: StreamKind::Video,
            ..Stream::default()
        }];
        assert_eq!(prepare(&p), Err(ClipError::NoAudio));
        p.streams = vec![audio(2, 0)];
        assert_eq!(prepare(&p), Err(ClipError::UnknownFormat));
        assert_eq!(ClipError::NoAudio.text(Lang::Es), "No tiene audio");
        assert_eq!(ClipError::UnknownFormat.text(Lang::Es), "Formato de audio desconocido");
        assert_eq!(ClipError::Decoder("moov atom not found".into()).text(Lang::Es), "moov atom not found");
    }

    #[test]
    fn clp_04_fades() {
        let s = shape(30.0, 48_000);
        assert_eq!(
            s,
            Shape {
                total: 1_440_000,
                fade_in: 12_000,
                fade_out: 96_000
            }
        );
        assert_eq!(s.gain(0), 0.0);
        assert_eq!(s.gain(6_000), 0.5);
        assert_eq!(s.gain(12_000), 1.0);
        assert_eq!(s.gain(700_000), 1.0);
        assert_eq!(s.gain(s.total - 96_000), 1.0);
        assert_eq!(s.gain(s.total - 48_000), 0.5);
        assert_eq!(s.gain(s.total), 0.0);
        // A clip of 4 s: the way out is a quarter of it, not 2 s.
        let short = shape(4.0, 1000);
        assert_eq!(
            short,
            Shape {
                total: 4000,
                fade_in: 250,
                fade_out: 1000
            }
        );
        // So short that the two ramps meet: the lower one wins.
        let tiny = shape(0.2, 1000);
        assert_eq!(tiny.gain(100), 0.4);
        let mut block = vec![1.0f32; 8];
        shape(1.0, 16).apply(0, &mut block);
        assert_eq!(block, [0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75]);
    }

    #[test]
    fn clp_05_ring_and_naps() {
        assert_eq!(RING_SAMPLES, 262_144);
        // At 48 kHz stereo the ring holds 2.7 s and the decoder naps 1.4 s.
        assert_eq!(nap_ms(RING_SAMPLES, 48_000), 1365);
        assert_eq!(nap_ms(RING_SAMPLES, 8_000), 1500);
        assert_eq!(nap_ms(1024, 192_000), 20);

        let ring = Ring::new(8);
        assert_eq!((ring.capacity(), ring.len(), ring.space()), (8, 0, 8));
        assert!(!ring.nearly_full());
        assert_eq!(ring.write(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), 6);
        assert!(!ring.nearly_full()); // a quarter free is still enough
        assert_eq!(ring.write(&[7.0, 8.0, 9.0]), 2); // what does not fit is not taken
        assert!(ring.nearly_full());
        let mut out = [0.0f32; 5];
        assert_eq!(ring.read(&mut out), 5);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 5.0]);
        // Round the end of the buffer.
        assert_eq!(ring.write(&[9.0, 10.0, 11.0, 12.0]), 4);
        let mut out = [0.0f32; 16];
        assert_eq!(ring.read(&mut out), 7);
        assert_eq!(out[..7], [6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
        assert!(ring.is_empty());
        assert_eq!(ring.read(&mut out), 0);
    }

    #[test]
    fn clp_05_ring_between_two_threads() {
        let ring = std::sync::Arc::new(Ring::new(64));
        let writer = {
            let ring = ring.clone();
            std::thread::spawn(move || {
                let mut next = 0u32;
                while next < 20_000 {
                    let block: Vec<f32> = (next..(next + 7).min(20_000)).map(|n| n as f32).collect();
                    next += ring.write(&block) as u32;
                }
            })
        };
        let mut got = Vec::new();
        let mut buf = [0.0f32; 5];
        while got.len() < 20_000 {
            let n = ring.read(&mut buf);
            got.extend_from_slice(&buf[..n]);
        }
        writer.join().unwrap();
        assert!(got.iter().enumerate().all(|(i, v)| *v == i as f32));
    }

    #[test]
    fn clp_06_and_07_timings() {
        assert_eq!((POLL_OPENING_MS, POLL_PLAYING_MS), (100, 250));
        assert_eq!((CLOSE_WAITS, CLOSE_WAIT_MS), (12, 8));
        let mut last = vec![1.0f32; 8];
        fade_to_silence(&mut last);
        assert_eq!(last, [0.75, 0.75, 0.5, 0.5, 0.25, 0.25, 0.0, 0.0]);
    }

    #[test]
    fn clp_08_position() {
        assert_eq!(position(0, 48_000, 30.0), 0.0);
        assert_eq!(position(72_000, 48_000, 30.0), 1.5);
        assert_eq!(position(48_000 * 40, 48_000, 30.0), 30.0);
        assert_eq!(position(10, 0, 30.0), 0.0);
    }

    #[test]
    fn clp_09_texts_of_the_player() {
        let p = Plan { start: 92.0, length: 30.0 };
        assert_eq!(time_text(15.0, p, Lang::Es), "1:47 · fragmento 1:32–2:02");
        assert_eq!(range_tip(p, Lang::Es), "Fragmento de 1:32 a 2:02");
        assert_eq!(bar_value(15.0, p), 500);
        assert_eq!(bar_value(99.0, p), 1000);
        assert_eq!(button_tip(State::Playing, Lang::Es), "Pausa (P)");
        assert_eq!(button_tip(State::Paused, Lang::Es), "Seguir (P)");
        assert_eq!(button_tip(State::Finished, Lang::Es), "Escuchar otra vez (P)");
        assert_eq!(
            hint(true, Lang::Es),
            "P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar"
        );
        assert_eq!(hint(false, Lang::Es), "←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar");
        assert_eq!(clock(59.6), "1:00");
        assert_eq!(time_text(0.0, p, Lang::En), "1:32 · fragment 1:32–2:02");
    }

    #[test]
    fn clp_03_samples_come_shaped_and_stop_at_the_end() {
        // Two seconds of a constant 1.0 at 100 Hz, and more than the clip
        // needs behind them: the decoder must stop by itself.
        let plan = Plan { start: 0.0, length: 2.0 };
        let raw: Vec<u8> = std::iter::repeat_n(1.0f32, 2 * 300).flat_map(f32::to_ne_bytes).collect();
        let mut d = Decoder::from_reader(Box::new(std::io::Cursor::new(raw)), plan, 100);
        let mut out = Vec::new();
        let mut blocks = 0;
        while d.read(&mut out, 37) > 0 {
            blocks += 1;
        }
        assert!(d.finished());
        assert_eq!(blocks, 6); // 200 frames in blocks of 37
        assert_eq!(out.len(), 400);
        // In over 25 frames, out over 50 (a quarter of 200).
        assert_eq!(out[0], 0.0);
        assert!((out[2 * 10] - 0.4).abs() < 1e-6);
        assert_eq!(out[2 * 100], 1.0);
        assert!((out[2 * 175] - 0.5).abs() < 1e-6);
        assert!(out[2 * 199] < 0.03);
        assert_eq!(out[2 * 60], out[2 * 60 + 1]);
    }

    #[test]
    fn clp_03_a_source_that_ends_early_ends_the_clip() {
        let plan = Plan { start: 0.0, length: 30.0 };
        // Ten frames and three stray bytes.
        let mut raw: Vec<u8> = std::iter::repeat_n(0.5f32, 20).flat_map(f32::to_ne_bytes).collect();
        raw.extend_from_slice(&[1, 2, 3]);
        let mut d = Decoder::from_reader(Box::new(std::io::Cursor::new(raw)), plan, 100);
        let mut out = Vec::new();
        assert_eq!(d.read(&mut out, 64), 10);
        assert_eq!(d.read(&mut out, 64), 0);
        assert!(!d.finished());
        assert_eq!(out.len(), 20);
    }
}
