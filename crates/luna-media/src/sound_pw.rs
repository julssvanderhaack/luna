//! CLP-11: the clip straight to PipeWire, as Luna 1.5.1 plays it: a node
//! named `luna-preview`, described and applied as «Luna», id and icon
//! `luna`, category Playback, role Music, latency `1024/rate`, connected by
//! the session manager. PipeWire turns the rate to the output's itself.
//! Everything of PipeWire lives in a thread of its own; the window's side
//! only sends it «pause», «play» and «stop».

use crate::player::{Output, Shared};
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use std::sync::Arc;

enum Say {
    Pause(bool),
    Stop,
}

/// The open output: the way to its thread, and the thread.
struct Node {
    say: pw::channel::Sender<Say>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Output for Node {
    fn pause(&mut self, paused: bool) {
        let _ = self.say.send(Say::Pause(paused));
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.say.send(Say::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The node at the file's rate, or why not (no PipeWire running, …): then
/// the caller tries the other outputs.
pub(crate) fn open(rate: u32, shared: Arc<Shared>) -> Result<Box<dyn Output>, String> {
    let (ready, started) = std::sync::mpsc::channel();
    let (say, heard) = pw::channel::channel();
    let thread = std::thread::Builder::new()
        .name("luna-preview".into())
        .spawn(move || {
            if let Err(e) = run(rate, shared, heard, &ready) {
                let _ = ready.send(Err(e.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
    match started.recv() {
        Ok(Ok(())) => Ok(Box::new(Node { say, thread: Some(thread) })),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err("PipeWire's thread ended".into()),
    }
}

fn run(rate: u32, shared: Arc<Shared>, heard: pw::channel::Receiver<Say>, ready: &std::sync::mpsc::Sender<Result<(), String>>) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    #[allow(unused_mut)]
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Playback",
        *pw::keys::MEDIA_ROLE => "Music",
        *pw::keys::APP_NAME => "Luna",
        *pw::keys::APP_ID => "luna",
        *pw::keys::APP_ICON_NAME => "luna",
        *pw::keys::NODE_NAME => "luna-preview",
        *pw::keys::NODE_DESCRIPTION => "Luna",
        *pw::keys::NODE_LATENCY => format!("1024/{rate}"),
    };
    // As Luna's test builds: into another sink (a null one), not heard.
    #[cfg(debug_assertions)]
    if let Some(target) = std::env::var("LUNA_AUDIO_TARGET").ok().filter(|t| !t.is_empty()) {
        props.insert(*pw::keys::TARGET_OBJECT, target);
    }
    let stream = pw::stream::StreamRc::new(core, "luna-preview", props)?;
    const STRIDE: usize = 2 * std::mem::size_of::<f32>();
    // Taken from the ring a block at a time; made once, here, so the
    // sound thread does not allocate.
    let scratch: Vec<f32> = Vec::with_capacity(16 * 1024);
    let _listener = stream
        .add_local_listener_with_user_data(scratch)
        .process(move |stream, scratch| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let requested = buffer.requested() as usize;
            let data = &mut buffer.datas_mut()[0];
            let frames = match data.data() {
                Some(bytes) => {
                    let mut frames = bytes.len() / STRIDE;
                    if requested > 0 {
                        frames = frames.min(requested);
                    }
                    scratch.clear();
                    scratch.resize(frames * 2, 0.0);
                    shared.fill(scratch, 2);
                    for (to, sample) in bytes[..frames * STRIDE].as_chunks_mut::<4>().0.iter_mut().zip(scratch.iter()) {
                        *to = sample.to_ne_bytes();
                    }
                    frames
                }
                None => 0,
            };
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = STRIDE as _;
            *chunk.size_mut() = (frames * STRIDE) as _;
        })
        .register()?;

    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(if cfg!(target_endian = "big") {
        spa::param::audio::AudioFormat::F32BE
    } else {
        spa::param::audio::AudioFormat::F32LE
    });
    info.set_rate(rate);
    info.set_channels(2);
    let mut position = [0; spa::param::audio::MAX_CHANNELS];
    position[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(position);
    let format = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa::sys::SPA_TYPE_OBJECT_Format,
            id: spa::sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        }),
    )
    .map_err(|_| pw::Error::CreationFailed)?
    .0
    .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&format).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )?;

    let (quit, playing) = (mainloop.clone(), stream.clone());
    let _heard = heard.attach(mainloop.loop_(), move |said| match said {
        Say::Pause(paused) => drop(playing.set_active(!paused)),
        Say::Stop => quit.quit(),
    });
    let _ = ready.send(Ok(()));
    mainloop.run();
    let _ = stream.disconnect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::player::{constant_source, Clip, Status};
    use std::time::{Duration, Instant};

    /// CLP-11 against the PipeWire that runs: three seconds of silence
    /// through the real output, which must take samples. Not run by
    /// default (it needs PipeWire); by hand, with `LUNA_AUDIO_TARGET` set
    /// to a null sink, while `pw-dump` looks at the node `luna-preview`.
    #[test]
    #[ignore]
    fn clp_11_a_node_of_pipewire() {
        let (clip, worker) = Clip::new(constant_source(3.0, 44_100, 0.0), crate::sound::device(), Box::new(|| {}));
        let worker = std::thread::spawn(move || worker.run());
        let t = Instant::now();
        let mut furthest = 0.0;
        while t.elapsed() < Duration::from_secs(5) {
            match clip.status() {
                Status::Sounding { position, .. } => furthest = f64::max(furthest, position),
                Status::Failed => panic!("no output"),
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!("played up to {furthest:.2} s");
        assert!(furthest > 1.0, "{furthest}");
        drop(clip);
        worker.join().unwrap();
    }
}
