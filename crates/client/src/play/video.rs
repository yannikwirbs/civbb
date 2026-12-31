//! A video (ADR 0317): each frame goes to `ffmpeg` through a pipe as it is made; without one there is only a message.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::{self, JoinHandle};

use image::RgbaImage;

/// How much of what the program says is kept.
const SAID: usize = 2048;
/// Before `-video_size`: quiet, and one frame on its way, not one for each core.
const BEFORE: &str = "-y -loglevel error -nostats -threads 1 -thread_queue_size 1 -filter_threads 1 -f rawvideo \
                      -pix_fmt rgba";
/// After `-i -`. At 2560 x 1440 ffmpeg takes 0.35 GB with these threads and x264 parameters, 1.6 GB without them.
/// H.264 has no odd sizes, hence `pad`.
const AFTER: &str = "-an -vf pad=ceil(iw/2)*2:ceil(ih/2)*2 -c:v libx264 -preset veryfast -crf 18 -threads 2 \
                     -x264-params rc-lookahead=0:sync-lookahead=0:bframes=0 -pix_fmt yuv420p -movflags +faststart";

/// A video being written.
pub(super) struct Video {
    child: Child,
    /// `None` once it is closed, or a write has failed.
    stdin: Option<ChildStdin>,
    said: Option<JoinHandle<Vec<u8>>>,
    path: PathBuf,
    size: [u32; 2],
    broken: bool,
}

impl Video {
    /// Begins `path` with `program`, which is `ffmpeg`: frames of `size`, `rate` of them a second.
    pub fn start(program: &str, path: &Path, size: [u32; 2], rate: f64) -> Result<Self, String> {
        let no = |e: std::io::Error| format!("{program} can't be started ({e})");
        let path = std::path::absolute(path).map_err(no)?;
        let mut child = Command::new(program)
            .args(BEFORE.split_whitespace())
            .args(["-video_size", &format!("{}x{}", size[0], size[1])])
            .args(["-framerate", &rate.to_string(), "-i", "-"])
            .args(AFTER.split_whitespace())
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(no)?;
        // Read to its end: a full pipe would stop both sides.
        let said = child.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut kept = Vec::new();
                let mut part = [0; 1024];
                while let Ok(n @ 1..) = pipe.read(&mut part) {
                    let room = SAID - kept.len();
                    kept.extend_from_slice(&part[..n.min(room)]);
                }
                kept
            })
        });
        Ok(Self {
            stdin: child.stdin.take(),
            child,
            said,
            path,
            size,
            broken: false,
        })
    }

    /// Writes the next frame; false, and not written, where it has another size than the video.
    pub fn frame(&mut self, picture: &RgbaImage) -> bool {
        if picture.dimensions() != (self.size[0], self.size[1]) {
            return false;
        }
        if let Some(pipe) = &mut self.stdin
            && pipe.write_all(picture.as_raw()).is_err()
        {
            self.broken = true;
            self.stdin = None;
        }
        true
    }

    /// Ends the video. Where it isn't whole, the file is deleted and the program's reason returned.
    pub fn finish(mut self) -> Result<(), String> {
        self.stdin = None;
        let status = self.child.wait().map_err(|e| e.to_string());
        if !self.broken && status.as_ref().is_ok_and(|s| s.success()) {
            return Ok(());
        }
        let said = self.said.take().and_then(|t| t.join().ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&self.path);
        // The first line says why, the last ones only that no file came of it.
        let said = String::from_utf8_lossy(&said);
        let first = said.lines().map(str::trim).find(|l| !l.is_empty());
        let why = first.map(|line| match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
            Some((_, rest)) => rest.to_owned(),
            None => line.to_owned(),
        });
        Err(why.unwrap_or_else(|| match status {
            Ok(status) => format!("ffmpeg ended with {status}"),
            Err(e) => e,
        }))
    }
}

impl Drop for Video {
    /// Leaves no program behind, whatever ends the run.
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    /// A file of this test's own.
    fn file(test: &str) -> PathBuf {
        std::env::temp_dir().join(format!("civbb-video-{test}-{}.mp4", std::process::id()))
    }

    /// False, and said, without `ffmpeg`.
    fn there() -> bool {
        let found = Command::new("ffmpeg").arg("-version").output().is_ok();
        if !found {
            eprintln!("skipped: ffmpeg can't be started");
        }
        found
    }

    fn grey(size: [u32; 2], k: u8) -> RgbaImage {
        RgbaImage::from_pixel(size[0], size[1], Rgba([20 + k * 18, 20 + k * 18, 20 + k * 18, 255]))
    }

    /// The frames of `path` in grey, one after the other.
    fn read(path: &Path) -> Vec<u8> {
        let mut command = Command::new("ffmpeg");
        command.args(["-loglevel", "error", "-threads", "1", "-i"]).arg(path);
        let out = command.args(["-f", "rawvideo", "-pix_fmt", "gray", "-"]).output();
        out.expect("ffmpeg").stdout
    }

    #[test]
    fn frame_n_is_frame_n() {
        if !there() {
            return;
        }
        for (size, [width, height]) in [([64, 32], [64, 32]), ([63, 33], [64, 34])] {
            let path = file(&format!("frames{}", size[0]));
            let mut video = Video::start("ffmpeg", &path, size, 30.0).expect("started");
            for k in 0..12 {
                assert!(video.frame(&grey(size, k)));
            }
            video.finish().expect("a video");
            let found = read(&path);
            let frame = width * height;
            assert_eq!(found.len(), 12 * frame, "{size:?}");
            for k in 0..12 {
                let middle = found[k * frame + height / 2 * width + width / 2];
                let wanted = 20 + k as u8 * 18;
                assert!(middle.abs_diff(wanted) <= 6, "frame {k}: {middle}, not {wanted}");
            }
            std::fs::remove_file(path).expect("removed");
        }
    }

    #[test]
    fn a_video_ends_where_the_size_changes() {
        if !there() {
            return;
        }
        let path = file("size");
        let mut video = Video::start("ffmpeg", &path, [64, 32], 30.0).expect("started");
        assert!(video.frame(&grey([64, 32], 0)));
        assert!(!video.frame(&grey([32, 64], 1)));
        video.finish().expect("a video");
        assert_eq!(read(&path).len(), 64 * 32);
        std::fs::remove_file(path).expect("removed");
    }

    #[test]
    fn without_ffmpeg_there_is_a_message() {
        let path = file("none");
        let why = Video::start("no-such-ffmpeg", &path, [64, 32], 30.0).err();
        assert!(why.is_some_and(|w| w.contains("no-such-ffmpeg")));
        assert!(!path.exists());
        // A program that ends at once: it doesn't know these arguments.
        let mut video = Video::start(env!("CARGO"), &path, [640, 360], 30.0).expect("started");
        for k in 0..12 {
            assert!(video.frame(&grey([640, 360], k)));
        }
        let why = video.finish().expect_err("no video");
        assert!(why.contains("argument"), "{why}");
        assert!(!path.exists());
    }
}
