//! CLP-01, CLP-11: the system's sound output for the clip, through `cpal`
//! (ALSA on Linux, which a PipeWire desktop takes in; WASAPI on Windows;
//! CoreAudio on macOS). Only with the feature `sound`. Nothing in the tests
//! comes here: they play the clip into a [`crate::player::Recorder`].

use crate::player::{Device, Output, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;

/// The open output: the stream, whose callback takes from the ring.
struct Stream(cpal::Stream);

impl Output for Stream {
    fn pause(&mut self, paused: bool) {
        let _ = if paused { self.0.pause() } else { self.0.play() };
    }
}

/// CLP-03: the default output at the rate of the file, in stereo if it
/// takes it, else with the channels it has (the first two get the clip).
fn open(rate: u32, shared: Arc<Shared>) -> Result<Box<dyn Output>, String> {
    let device = cpal::default_host().default_output_device().ok_or_else(|| "no sound output".to_string())?;
    let own = device.default_output_config().map(|c| c.channels()).unwrap_or(2);
    let mut last = String::new();
    for channels in [2, own] {
        let config = cpal::StreamConfig {
            channels,
            sample_rate: rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let take = shared.clone();
        let built = device.build_output_stream::<f32, _, _>(config, move |out: &mut [f32], _| take.fill(out, usize::from(channels)), |_| {}, None);
        match built {
            Ok(stream) => {
                stream.play().map_err(|e| e.to_string())?;
                return Ok(Box::new(Stream(stream)));
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// The [`Device`] of the system.
pub fn device() -> Device {
    Box::new(open)
}
