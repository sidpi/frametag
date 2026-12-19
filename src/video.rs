use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use ffmpeg_sidecar::download::FfmpegDownloadProgressEvent;
use ffmpeg_sidecar::event::{FfmpegEvent, LogLevel};
use ffmpeg_sidecar::ffmpeg_time_duration::FfmpegTimeDuration;
use serde_json::Value;

#[derive(Clone, Default)]
pub struct MediaInfo {
    pub path: String,
    pub container: String,
    pub duration: f64,
    pub size_bytes: u64,
    pub bitrate: u64,
    pub video_codec: String,
    pub width: u64,
    pub height: u64,
    pub audio_codec: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub comment: String,
    pub genre: String,
    pub date: String,
    pub streams: Vec<StreamInfo>,
}

#[derive(Clone, Default)]
pub struct StreamInfo {
    pub kind: String,
    pub codec: String,
    pub detail: String,
}

pub const TAG_FIELDS: [&str; 6] = ["title", "artist", "album", "comment", "genre", "date"];

fn silent_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

pub fn ffmpeg_ready() -> bool {
    ffmpeg_sidecar::command::ffmpeg_is_installed() && ffmpeg_sidecar::ffprobe::ffprobe_is_installed()
}

pub fn install_ffmpeg() -> Result<(), String> {
    install_ffmpeg_with_progress(|_| {})
}

pub fn install_ffmpeg_with_progress(report: impl Fn(f64)) -> Result<(), String> {
    if ffmpeg_ready() {
        report(1.0);
        return Ok(());
    }

    let result = ffmpeg_sidecar::download::auto_download_with_progress(|event| {
        let fraction = match event {
            FfmpegDownloadProgressEvent::Starting => 0.0,
            FfmpegDownloadProgressEvent::Downloading {
                total_bytes,
                downloaded_bytes,
            } if total_bytes > 0 => downloaded_bytes as f64 / total_bytes as f64 * 0.95,
            FfmpegDownloadProgressEvent::Downloading { .. } => 0.0,
            FfmpegDownloadProgressEvent::UnpackingArchive => 0.96,
            FfmpegDownloadProgressEvent::Done => 1.0,
        };
        report(fraction.clamp(0.0, 1.0));
    });

    result.map_err(|error| format!("Download failed: {error}"))?;
    report(1.0);
    Ok(())
}

pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()));
    }

    let output = silent_command(ffmpeg_sidecar::ffprobe::ffprobe_path())
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .map_err(|_| "FFprobe is not available yet. Download FFmpeg to read metadata.".to_string())?;

    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            "FFprobe could not read this file.".to_string()
        } else {
            detail
        });
    }

    let root: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not parse probe output: {error}"))?;

    let mut info = MediaInfo::default();
    info.path = path.display().to_string();

    let format = &root["format"];
    let format_names: Vec<&str> = format["format_name"]
        .as_str()
        .unwrap_or("")
        .split(',')
        .collect();
    info.container = if format_names.contains(&"mp4") {
        "mp4".to_string()
    } else {
        format_names.first().copied().unwrap_or("").to_string()
    };
    info.duration = format["duration"]
        .as_str()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0.0);
    info.size_bytes = format["size"]
        .as_str()
        .and_then(|text| text.parse().ok())
        .unwrap_or_else(|| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0));
    info.bitrate = format["bit_rate"]
        .as_str()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);

    if let Some(tags) = format["tags"].as_object() {
        for (key, value) in tags {
            let Some(text) = value.as_str() else {
                continue;
            };
            match key.to_lowercase().as_str() {
                "title" => info.title = text.to_string(),
                "artist" => info.artist = text.to_string(),
                "album" => info.album = text.to_string(),
                "comment" => info.comment = text.to_string(),
                "genre" => info.genre = text.to_string(),
                "date" | "year" => {
                    if info.date.is_empty() {
                        info.date = text.to_string();
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(streams) = root["streams"].as_array() {
        for stream in streams {
            let kind = stream["codec_type"].as_str().unwrap_or("data").to_string();
            let codec = stream["codec_name"].as_str().unwrap_or("unknown").to_string();
            let detail = match kind.as_str() {
                "video" => {
                    let width = stream["width"].as_u64().unwrap_or(0);
                    let height = stream["height"].as_u64().unwrap_or(0);
                    if info.video_codec.is_empty() {
                        info.video_codec = codec.clone();
                        info.width = width;
                        info.height = height;
                    }
                    format!("{width}×{height}")
                }
                "audio" => {
                    if info.audio_codec.is_empty() {
                        info.audio_codec = codec.clone();
                    }
                    let rate = stream["sample_rate"].as_str().unwrap_or("0");
                    let channels = stream["channels"].as_u64().unwrap_or(0);
                    format!("{rate} Hz · {channels} ch")
                }
                _ => String::new(),
            };
            info.streams.push(StreamInfo { kind, codec, detail });
        }
    }

    Ok(info)
}

pub fn set_tags_with_progress(
    path: &Path,
    tags: &[(String, String)],
    report: impl Fn(f64),
) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()));
    }

    let filtered: Vec<(String, String)> = tags
        .iter()
        .filter(|(key, _)| TAG_FIELDS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_lowercase();

    if matches!(extension.as_str(), "mp4" | "m4v" | "m4a" | "mov" | "m4b") {
        if let Ok(()) = write_mp4_tags(path, &filtered) {
            report(1.0);
            return Ok(());
        }
    }

    write_ffmpeg_tags(path, &filtered, true, &report)
        .or_else(|_| write_ffmpeg_tags(path, &filtered, false, &report))
}

fn write_mp4_tags(path: &Path, tags: &[(String, String)]) -> Result<(), String> {
    let mut tag = mp4ameta::Tag::read_from_path(path)
        .map_err(|error| format!("MP4 reader failed: {error}."))?;

    for (key, value) in tags {
        match key.as_str() {
            "title" => {
                if value.is_empty() {
                    tag.remove_title();
                } else {
                    tag.set_title(value.as_str());
                }
            }
            "artist" => {
                if value.is_empty() {
                    tag.remove_artists();
                } else {
                    tag.set_artist(value.as_str());
                }
            }
            "album" => {
                if value.is_empty() {
                    tag.remove_album();
                } else {
                    tag.set_album(value.as_str());
                }
            }
            "comment" => {
                if value.is_empty() {
                    tag.remove_comments();
                } else {
                    tag.set_comment(value.as_str());
                }
            }
            "genre" => {
                if value.is_empty() {
                    tag.remove_genres();
                } else {
                    tag.set_genre(value.as_str());
                }
            }
            "date" => {
                if value.is_empty() {
                    tag.remove_year();
                } else {
                    tag.set_year(value.as_str());
                }
            }
            _ => {}
        }
    }

    tag.write_to_path(path)
        .map_err(|error| format!("MP4 writer failed: {error}."))
}

fn write_ffmpeg_tags(
    path: &Path,
    tags: &[(String, String)],
    map_all: bool,
    report: &dyn Fn(f64),
) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "Invalid file name.".to_string())?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(file_name);
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .ok_or_else(|| "The file needs an extension so FFmpeg knows the output format.".to_string())?;

    let temp_path = parent.join(format!("{stem}.title-changer-tmp.{extension}"));

    let mut command = ffmpeg_sidecar::command::FfmpegCommand::new();
    command
        .hide_banner()
        .overwrite()
        .input(path)
        .arg("-map_metadata")
        .arg("0");

    if map_all {
        command.arg("-map").arg("0");
    }

    command.arg("-c").arg("copy");

    for (key, value) in tags {
        command.arg("-metadata").arg(format!("{key}={value}"));
    }

    command.output(&temp_path);

    let mut child = command
        .spawn()
        .map_err(|_| "FFmpeg is not available yet. Download FFmpeg first.".to_string())?;

    let mut events = match child.iter() {
        Ok(iterator) => iterator,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("FFmpeg could not start: {error}"));
        }
    };

    let metadata = match events.collect_metadata() {
        Ok(metadata) => metadata,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("FFmpeg could not read the file: {error}"));
        }
    };

    let total = metadata.duration().filter(|duration| *duration > 0.0);
    let mut errors = Vec::new();
    report(0.0);

    for event in events {
        match event {
            FfmpegEvent::Progress(progress) => {
                if let (Some(total), Some(elapsed)) =
                    (total, FfmpegTimeDuration::from_str(&progress.time))
                {
                    report((elapsed.as_seconds() / total).clamp(0.0, 0.99));
                }
            }
            FfmpegEvent::Error(message) => errors.push(message),
            FfmpegEvent::Log(LogLevel::Error, message)
            | FfmpegEvent::Log(LogLevel::Fatal, message) => errors.push(message),
            _ => {}
        }
    }

    let status = child
        .wait()
        .map_err(|error| format!("FFmpeg failed to run: {error}"))?;

    if !status.success() {
        let _ = std::fs::remove_file(&temp_path);
        let last_line = errors
            .iter()
            .rev()
            .map(|line| line.trim())
            .find(|line| !line.is_empty())
            .unwrap_or("");
        return Err(if last_line.is_empty() {
            "FFmpeg could not rewrite this file.".to_string()
        } else {
            format!("{stem}: {last_line}")
        });
    }

    replace_file(&temp_path, path)?;
    report(1.0);
    Ok(())
}

fn replace_file(temp: &Path, target: &Path) -> Result<(), String> {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let backup = target.with_file_name(format!("{file_name}.title-changer-backup"));
    let _ = std::fs::remove_file(&backup);

    std::fs::rename(target, &backup)
        .map_err(|error| format!("Could not prepare {}: {error}", target.display()))?;

    match std::fs::rename(temp, target) {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::rename(&backup, target);
            Err(format!("Could not replace {}: {error}", target.display()))
        }
    }
}

pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "—".to_string();
    }
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_bitrate(bits_per_second: u64) -> String {
    if bits_per_second == 0 {
        return "—".to_string();
    }
    if bits_per_second >= 1_000_000 {
        format!("{:.1} Mbps", bits_per_second as f64 / 1_000_000.0)
    } else {
        format!("{} kbps", bits_per_second / 1_000)
    }
}
