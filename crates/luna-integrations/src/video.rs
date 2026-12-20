//! Fotogramas para las miniaturas y la reproducción visual de la vista previa.

use crate::exec;
use image::RgbaImage;
use luna_core::bg::Task;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub const FPS: u32 = 12;
pub const SIZE: (u32, u32) = (640, 360);

fn ffmpeg() -> Option<&'static Path> {
    static PROGRAM: OnceLock<Option<PathBuf>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| exec::find_program("ffmpeg", &[], |_| false))
        .as_deref()
}

fn command(path: &Path, at: f64, live: bool) -> Option<std::process::Command> {
    let path = std::fs::canonicalize(luna_platform::long_path(path)).ok()?;
    let mut cmd = exec::command(ffmpeg()?, !live);
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-threads",
        "2",
    ]);
    if live {
        cmd.arg("-re");
    }
    cmd.arg("-ss").arg(format!("{at:.3}")).arg("-i").arg(path);
    cmd.args(["-map", "0:V:0", "-an", "-sn", "-dn", "-filter_threads", "1"]);
    Some(cmd)
}

pub fn frame(path: &Path, fit: (u32, u32), at: f64, task: &Task) -> Option<RgbaImage> {
    if task.is_cancelled() {
        return None;
    }
    let mut cmd = command(path, at, false)?;
    let (w, h) = (fit.0.clamp(1, 2048), fit.1.clamp(1, 2048));
    let scale =
        format!("scale=w='min(iw,{w})':h='min(ih,{h})':force_original_aspect_ratio=decrease");
    cmd.args([
        "-vf",
        &scale,
        "-frames:v",
        "1",
        "-f",
        "image2pipe",
        "-vcodec",
        "ppm",
        "pipe:1",
    ]);
    let out = exec::capture(cmd, None, Some(Duration::from_secs(8)), Some(&task.cancel)).ok()?;
    if !out.ok() {
        return None;
    }
    Some(
        image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Pnm)
            .ok()?
            .into_rgba8(),
    )
}

pub fn play(path: &Path, at: f64, task: &Task, mut picture: impl FnMut(&[u8], f64)) -> bool {
    if task.is_cancelled() {
        return false;
    }
    let Some(mut cmd) = command(path, at, true) else {
        return false;
    };
    let (w, h) = SIZE;
    let filter = format!("fps={FPS},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2");
    cmd.args([
        "-vf", &filter, "-pix_fmt", "rgba", "-threads", "1", "-f", "rawvideo", "pipe:1",
    ]);
    exec::stream(cmd, &task.cancel, |reader| {
        let mut frame = vec![0; (w * h * 4) as usize];
        let mut index = 0;
        while !task.is_cancelled() && reader.read_exact(&mut frame).is_ok() {
            picture(&frame, at + index as f64 / f64::from(FPS));
            index += 1;
        }
        index
    })
    .is_ok_and(|(frames, result)| frames > 0 && result.ok())
}
