//! Read local videos as bounded batches of standard MCP image blocks.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::rpc::{ToolOutput, tool_def};

pub fn definition() -> Value {
    tool_def(
        "video_frames",
        "Read local project or attached video as JPEGs. Seek by seconds, then skip start_frame frames (zero-based). Defaults to 4 consecutive frames. Increase step to sample. No audio.",
        json!({
            "path":{"type":"string"},
            "seconds":{"type":"number","minimum":0},
            "start_frame":{"type":"integer","minimum":0},
            "step":{"type":"integer","minimum":1},
            "count":{"type":"integer","minimum":1,"maximum":8},
            "size":{"type":"integer","minimum":128,"maximum":1280,"description":"Longest edge in pixels, default 768."}
        }),
        &["path"],
    )
}

fn number(args: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64, String> {
    match args.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| format!("{key} must be an integer from {min} to {max}.")),
    }
}

fn local(path: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    if path.components().any(|c| {
        matches!(c, std::path::Component::Prefix(p)
        if !matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    }) {
        return Err("Use a local video, not a network share or device.".into());
    }
    path.canonicalize().map_err(|_| "Could not find the local video or project folder.".into())
}

fn ffmpeg() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-threads",
        "1",
        "-filter_threads",
        "1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    cmd
}

pub fn frames(
    folder: &Path,
    args: &Value,
    attachments: impl FnOnce() -> Vec<PathBuf>,
) -> Result<ToolOutput, String> {
    let input = args["path"].as_str().ok_or("Provide a local video path.")?;
    let seconds = args
        .get("seconds")
        .map_or(Some(0.0), Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or("seconds must be nonnegative.")?;
    let start = number(args, "start_frame", 0, 0, u32::MAX.into())?;
    let step = number(args, "step", 1, 1, u32::MAX.into())?;
    let count = number(args, "count", 4, 1, 8)?;
    let size = number(args, "size", 768, 128, 1280)?;
    let path = local(&folder.join(input))?;
    if !path.starts_with(local(folder)?)
        && !attachments().iter().any(|p| local(p).is_ok_and(|a| a == path))
    {
        return Err("Use a video in this chat's folder or attach it to this chat.".into());
    }
    if !path.is_file() {
        return Err("Choose a regular video file.".into());
    }
    // Restrict demuxers too: playlists and concat scripts could reference other files.
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let filter = format!(
        "trim=start_frame={start},select=not(mod(n\\,{step})),scale={size}:{size}:force_original_aspect_ratio=decrease:force_divisible_by=2"
    );
    if path.to_string_lossy().to_lowercase().ends_with(".video.json") {
        return Err(
            "This is a project of the video editor, not a film: video_look shows it.".into()
        );
    }
    let mut cmd = ffmpeg();
    cmd.current_dir(dir.path()).args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,gif",
    ]);
    if seconds > 0.0 {
        cmd.arg("-ss").arg(seconds.to_string());
    }
    let mut child = cmd
        .arg("-i")
        .arg(&path)
        .args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-frames:v",
            &count.to_string(),
            "-threads",
            "1",
            "-q:v",
            "3",
            "%02d.jpg",
        ])
        .spawn()
        .map_err(|e| format!("Could not start FFmpeg. Check PATH. {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err(
                    "FFmpeg could not decode this clip. Check its format and video stream.".into(),
                );
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "Video decoding stopped. Seek with seconds or request fewer frames.".into()
                );
            }
        }
    }
    let mut result = ToolOutput::text(format!(
        "Video frames after seeking to {seconds}s. Offsets are zero-based. No audio. Movement, cuts, \
         tracking, sound graphs: media_guide."
    ));
    let mut n = 0;
    for i in 0..count {
        let file = dir.path().join(format!("{:02}.jpg", i + 1));
        if !file.exists() {
            break;
        }
        let data = std::fs::read(file).map_err(|e| e.to_string())?;
        let offset = start + i * step;
        result.content.push(json!({"type":"text","text":format!("Frame {offset}")}));
        result
            .content
            .push(json!({"type":"image","mimeType":"image/jpeg","data":STANDARD.encode(data)}));
        n += 1;
    }
    if n == 0 {
        return Err("No frames at this position. Try an earlier time or frame.".into());
    }
    if n < count {
        result.content.push(json!({"type":"text","text":"End of video."}));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_outside_files_and_excessive_batches() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::NamedTempFile::new().unwrap();
        let args = json!({"path":other.path()});
        assert!(frames(dir.path(), &args, Vec::new).is_err());
        assert!(frames(dir.path(), &json!({"path":"a","count":9}), Vec::new).is_err());
        assert!(frames(dir.path(), &json!({"path":"a","step":0}), Vec::new).is_err());
    }

    #[test]
    fn reads_consecutive_sampled_and_attached_video_frames() {
        if ffmpeg().arg("-version").status().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test clip.avi");
        assert!(
            ffmpeg()
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=160x120:rate=5:duration=2",
                    "-c:v",
                    "mjpeg",
                    "-threads",
                    "1"
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let all =
            frames(dir.path(), &json!({"path":"test clip.avi","count":8,"size":160}), Vec::new)
                .unwrap();
        assert_eq!(all.content.len(), 17);
        let other = tempfile::tempdir().unwrap();
        let sample = frames(
            other.path(),
            &json!({"path":path,"start_frame":1,"step":3,"count":3,"size":160}),
            || vec![path.clone()],
        )
        .unwrap();
        for (i, frame) in [1, 4, 7].into_iter().enumerate() {
            assert_eq!(sample.content[i * 2 + 1]["text"], format!("Frame {frame}"));
            let img = &sample.content[i * 2 + 2];
            assert_eq!(img["mimeType"], "image/jpeg");
            assert_eq!(img, &all.content[frame * 2 + 2]);
            assert!(
                STANDARD.decode(img["data"].as_str().unwrap()).unwrap().starts_with(&[255, 216])
            );
        }
        assert_ne!(sample.content[2], sample.content[4]);
        let seek =
            frames(dir.path(), &json!({"path":path,"seconds":1,"count":1,"size":160}), Vec::new)
                .unwrap();
        assert_eq!(seek.content[2], all.content[12]);
        assert!(frames(dir.path(), &json!({"path":path,"start_frame":10}), Vec::new).is_err());
    }
}
