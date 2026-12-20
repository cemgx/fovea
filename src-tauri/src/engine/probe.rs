use crate::engine::discovery::ToolPaths;
use crate::engine::process::command_no_window;
use crate::engine::{EngineError, EngineResult, MediaType};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentSplit {
    pub seg_index: usize,
    pub start_pts: f64,
    pub end_pts: Option<f64>,
    pub expected_frames: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaProbe {
    pub path: String,
    pub file_name: String,
    pub media_type: MediaType,
    pub coded_width: u32,
    pub coded_height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub rotation: i32,
    pub codec: String,
    pub pix_fmt: Option<String>,
    pub has_b_frames: i32,
    pub r_frame_rate: f64,
    pub avg_frame_rate: f64,
    pub nb_frames: u64,
    pub duration_secs: f64,
    pub file_size: u64,
    pub audio_streams: usize,
    pub subtitle_streams: usize,
    pub is_open_gop: bool,
    pub is_vfr: bool,
    pub keyframe_timestamps: Vec<f64>,
    pub segment_splits: Vec<SegmentSplit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pts_90k: Option<Vec<i64>>,
    pub thumbnail_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeJson {
    format: Option<FfprobeFormat>,
    streams: Option<Vec<FfprobeStream>>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    format_name: Option<String>,
    duration: Option<String>,
    size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    pix_fmt: Option<String>,
    has_b_frames: Option<i32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    nb_read_frames: Option<String>,
    nb_frames: Option<String>,
    duration: Option<String>,
    tags: Option<serde_json::Value>,
    side_data_list: Option<Vec<serde_json::Value>>,
}

pub fn parse_rational(expr: &str) -> f64 {
    let trimmed = expr.trim();
    if let Some((num, den)) = trimmed.split_once('/') {
        let n = num.trim().parse::<f64>().unwrap_or(0.0);
        let d = den.trim().parse::<f64>().unwrap_or(0.0);
        if d > 0.0 {
            return n / d;
        }
    }
    trimmed.parse::<f64>().unwrap_or(0.0)
}

fn is_image_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "avif" | "jfif"
    )
}

fn extract_rotation(stream: &FfprobeStream) -> i32 {
    if let Some(side_data) = &stream.side_data_list {
        for item in side_data {
            if item.get("side_data_type").and_then(|v| v.as_str()) == Some("Display Matrix") {
                if let Some(rot) = item.get("rotation") {
                    if let Some(i) = rot.as_i64() {
                        return i as i32;
                    }
                    if let Some(f) = rot.as_f64() {
                        return f.round() as i32;
                    }
                    if let Some(s) = rot.as_str() {
                        if let Ok(f) = s.parse::<f64>() {
                            return f.round() as i32;
                        }
                    }
                }
            }
        }
    }
    if let Some(tags) = &stream.tags {
        if let Some(rot_str) = tags.get("rotate").and_then(|v| v.as_str()) {
            if let Ok(val) = rot_str.trim().parse::<i32>() {
                return val;
            }
        }
    }
    0
}

pub fn display_dimensions(coded_w: u32, coded_h: u32, rotation: i32) -> (u32, u32) {
    let norm = rotation.rem_euclid(360);
    if norm == 90 || norm == 270 {
        (coded_h, coded_w)
    } else {
        (coded_w, coded_h)
    }
}

/// Analyze video packets from `ffprobe -show_entries packet=pts_time,dts_time,flags -of csv=p=0`
/// to detect Open-GOP, VFR, keyframe splits, and exact `pts_90k`.
pub fn analyze_video_packets(
    csv_output: &str,
    r_fps: f64,
    avg_fps: f64,
    segment_duration_secs: f64,
) -> (bool, bool, Vec<f64>, Vec<SegmentSplit>, Option<Vec<i64>>) {
    let mut keyframes: Vec<f64> = Vec::new();
    let mut all_pts: Vec<f64> = Vec::new();
    let mut is_open_gop = false;
    let mut last_key_pts: Option<f64> = None;

    for line in csv_output.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let pts_opt = if parts[0] != "N/A" && !parts[0].is_empty() {
            parts[0].parse::<f64>().ok()
        } else if parts[1] != "N/A" && !parts[1].is_empty() {
            parts[1].parse::<f64>().ok()
        } else {
            None
        };

        if let Some(pts) = pts_opt {
            all_pts.push(pts);
            let flags = parts[2];
            if flags.starts_with('K') {
                keyframes.push(pts);
                last_key_pts = Some(pts);
            } else if let Some(k_pts) = last_key_pts {
                if pts < k_pts - 0.0001 {
                    is_open_gop = true;
                }
            }
        }
    }

    all_pts.sort_by(|a, b| a.total_cmp(b));
    keyframes.sort_by(|a, b| a.total_cmp(b));
    keyframes.dedup_by(|a, b| (*a - *b).abs() < 1e-6);

    // VFR detection:
    // 1) r_frame_rate vs avg_frame_rate differs by > 1%
    let rate_vfr = if r_fps > 0.0 && avg_fps > 0.0 {
        ((r_fps - avg_fps).abs() / avg_fps.max(r_fps)) > 0.01
    } else {
        false
    };

    // 2) Distinct frame PTS deltas vary by > 2 ms (ignore first/last transition noise if only 1)
    let mut delta_vfr = false;
    if all_pts.len() >= 4 {
        let mut deltas: Vec<f64> = all_pts
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| *d > 0.0001)
            .collect();
        if deltas.len() >= 3 {
            deltas.sort_by(|a, b| a.total_cmp(b));
            let p05 = deltas[(deltas.len() as f64 * 0.05) as usize];
            let p95 = deltas[((deltas.len() - 1) as f64 * 0.95) as usize];
            if (p95 - p05) > 0.002 {
                delta_vfr = true;
            }
        }
    }
    let is_vfr = rate_vfr || delta_vfr;

    // Keyframe split plan
    let mut split_pts: Vec<f64> = Vec::new();
    if let Some(&first_k) = keyframes.first() {
        split_pts.push(first_k);
        for &k in keyframes.iter().skip(1) {
            if let Some(&last_s) = split_pts.last() {
                if (k - last_s) >= (segment_duration_secs - 0.001) {
                    split_pts.push(k);
                }
            }
        }
    } else if let Some(&first_p) = all_pts.first() {
        split_pts.push(first_p);
    }

    let mut segment_splits = Vec::with_capacity(split_pts.len());
    for (j, &start_pts) in split_pts.iter().enumerate() {
        let end_pts = split_pts.get(j + 1).copied();
        let expected_frames = all_pts
            .iter()
            .filter(|&&p| {
                p >= start_pts - 0.0001 && end_pts.map_or(true, |end| p < end - 0.0001)
            })
            .count() as u64;
        segment_splits.push(SegmentSplit {
            seg_index: j,
            start_pts,
            end_pts,
            expected_frames,
        });
    }

    let pts_90k = if is_vfr && !all_pts.is_empty() {
        let base = all_pts[0];
        let mut pts_vec: Vec<i64> = all_pts
            .iter()
            .map(|&t| ((t - base) * 90_000.0).round() as i64)
            .collect();
        // Guarantee strictly monotonic 90kHz ticks (no zero or negative step)
        for i in 1..pts_vec.len() {
            if pts_vec[i] <= pts_vec[i - 1] {
                pts_vec[i] = pts_vec[i - 1] + 1;
            }
        }
        Some(pts_vec)
    } else {
        None
    };

    (is_open_gop, is_vfr, keyframes, segment_splits, pts_90k)
}

pub fn generate_thumbnail(
    ffmpeg: &Path,
    input_path: &Path,
    media_type: MediaType,
    duration_secs: f64,
    thumb_cache_dir: &Path,
) -> Option<String> {
    if std::fs::create_dir_all(thumb_cache_dir).is_err() {
        return None;
    }

    let meta = std::fs::metadata(input_path).ok()?;
    let size = meta.len();
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let key_input = format!("{}|{}|{}", input_path.to_string_lossy(), size, mtime_ns);
    let hash = blake3::hash(key_input.as_bytes()).to_hex();
    let thumb_path = thumb_cache_dir.join(format!("{}.webp", &hash[..16]));

    if thumb_path.is_file() {
        return Some(thumb_path.to_string_lossy().into_owned());
    }

    let tmp_path = thumb_cache_dir.join(format!("{}.tmp.webp", &hash[..16]));
    let seek_secs = if media_type == MediaType::Video && duration_secs > 1.5 {
        (duration_secs * 0.1).min(2.0)
    } else {
        0.0
    };

    let run_thumb = |seek: f64| -> bool {
        let mut cmd = command_no_window(ffmpeg);
        cmd.args(["-hide_banner", "-v", "error", "-y"]);
        if seek > 0.0 {
            cmd.args(["-ss", &format!("{seek:.3}")]);
        }
        cmd.arg("-i")
            .arg(input_path)
            .args([
                "-vf",
                "scale='min(480,iw)':-2:flags=lanczos",
                "-vframes",
                "1",
                "-c:v",
                "libwebp",
                "-quality",
                "82",
            ])
            .arg(&tmp_path);
        match cmd.output() {
            Ok(out) => out.status.success() && tmp_path.is_file(),
            Err(_) => false,
        }
    };

    let ok = run_thumb(seek_secs) || (seek_secs > 0.0 && run_thumb(0.0));
    if ok {
        let _ = std::fs::rename(&tmp_path, &thumb_path);
        if thumb_path.is_file() {
            return Some(thumb_path.to_string_lossy().into_owned());
        }
    }
    let _ = std::fs::remove_file(&tmp_path);
    None
}

pub fn default_thumb_cache_dir() -> PathBuf {
    crate::db::Database::default_app_data_dir()
        .join("cache")
        .join("thumbs")
}

pub fn probe_media(
    tools: &ToolPaths,
    path: &Path,
    thumb_cache_dir: Option<&Path>,
    segment_duration_secs: f64,
) -> EngineResult<MediaProbe> {
    if !path.is_file() {
        return Err(EngineError::NotFound(format!(
            "File does not exist: {}",
            path.display()
        )));
    }

    let ffprobe = tools
        .ffprobe
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("ffprobe.exe".to_string()))?;

    let meta = std::fs::metadata(path)?;
    let file_size = meta.len();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let ext_is_image = is_image_extension(path);

    let mut cmd = command_no_window(ffprobe);
    cmd.args(["-v", "error", "-show_format", "-show_streams"]);
    if !ext_is_image {
        cmd.arg("-count_frames");
    }
    cmd.args(["-print_format", "json"]).arg(path);

    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(EngineError::ProbeFailed(format!(
            "ffprobe failed for {}: {}",
            path.display(),
            stderr.trim()
        )));
    }

    let parsed: FfprobeJson = serde_json::from_slice(&out.stdout)
        .map_err(|e| EngineError::ProbeFailed(format!("Invalid ffprobe JSON: {e}")))?;

    let streams = parsed.streams.unwrap_or_default();
    let format = parsed.format;

    let video_stream = streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"))
        .ok_or_else(|| {
            EngineError::ProbeFailed(format!("No video/image stream found in {}", path.display()))
        })?;

    let audio_streams = streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("audio"))
        .count();
    let subtitle_streams = streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("subtitle"))
        .count();

    let fmt_name = format
        .as_ref()
        .and_then(|f| f.format_name.as_deref())
        .unwrap_or("");
    let fmt_is_image = fmt_name.contains("image2")
        || fmt_name.contains("_pipe")
        || fmt_name == "bmp"
        || fmt_name == "png"
        || fmt_name == "webp";

    let coded_width = video_stream.width.unwrap_or(0);
    let coded_height = video_stream.height.unwrap_or(0);
    if coded_width == 0 || coded_height == 0 {
        return Err(EngineError::ProbeFailed(format!(
            "Zero dimensions in {}",
            path.display()
        )));
    }

    let rotation = extract_rotation(video_stream);
    let (display_width, display_height) = display_dimensions(coded_width, coded_height, rotation);

    let codec = video_stream
        .codec_name
        .clone()
        .unwrap_or_else(|| "unknown".to_string());
    let pix_fmt = video_stream.pix_fmt.clone();
    let has_b_frames = video_stream.has_b_frames.unwrap_or(0);
    let r_frame_rate = video_stream
        .r_frame_rate
        .as_deref()
        .map(parse_rational)
        .unwrap_or(0.0);
    let avg_frame_rate = video_stream
        .avg_frame_rate
        .as_deref()
        .map(parse_rational)
        .unwrap_or(r_frame_rate);

    let nb_frames_raw = video_stream
        .nb_read_frames
        .as_deref()
        .or(video_stream.nb_frames.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let duration_secs = format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .or(video_stream.duration.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let media_type = if ext_is_image || (fmt_is_image && audio_streams == 0 && nb_frames_raw <= 1) {
        MediaType::Image
    } else {
        MediaType::Video
    };

    let (is_open_gop, is_vfr, keyframe_timestamps, segment_splits, pts_90k, nb_frames) =
        if media_type == MediaType::Video {
            let pkt_out = command_no_window(ffprobe)
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "packet=pts_time,dts_time,flags",
                    "-of",
                    "csv=p=0",
                ])
                .arg(path)
                .output()?;

            let csv = String::from_utf8_lossy(&pkt_out.stdout);
            let (open_gop, vfr, keyframes, splits, pts) =
                analyze_video_packets(&csv, r_frame_rate, avg_frame_rate, segment_duration_secs);
            let frame_count = if nb_frames_raw > 0 {
                nb_frames_raw
            } else {
                splits.iter().map(|s| s.expected_frames).sum()
            };
            (open_gop, vfr, keyframes, splits, pts, frame_count)
        } else {
            (false, false, Vec::new(), Vec::new(), None, 1)
        };

    let thumbnail_path = if let Some(ffmpeg) = &tools.ffmpeg {
        let dir_owned;
        let cache_dir = match thumb_cache_dir {
            Some(d) => d,
            None => {
                dir_owned = default_thumb_cache_dir();
                &dir_owned
            }
        };
        generate_thumbnail(ffmpeg, path, media_type, duration_secs, cache_dir)
    } else {
        None
    };

    let probed_size = format
        .as_ref()
        .and_then(|f| f.size.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(file_size);

    Ok(MediaProbe {
        path: path.to_string_lossy().into_owned(),
        file_name,
        media_type,
        coded_width,
        coded_height,
        display_width,
        display_height,
        rotation,
        codec,
        pix_fmt,
        has_b_frames,
        r_frame_rate,
        avg_frame_rate,
        nb_frames,
        duration_secs,
        file_size: probed_size,
        audio_streams,
        subtitle_streams,
        is_open_gop,
        is_vfr,
        keyframe_timestamps,
        segment_splits,
        pts_90k,
        thumbnail_path,
    })
}

/// Fast frame count + duration helper used during segment and final gate verification.
pub fn probe_frame_count_and_duration(
    ffprobe: &Path,
    path: &Path,
) -> EngineResult<(u64, f64)> {
    let out = command_no_window(ffprobe)
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-select_streams",
            "v:0",
            "-count_frames",
            "-print_format",
            "json",
        ])
        .arg(path)
        .output()?;

    if !out.status.success() {
        return Err(EngineError::ProbeFailed(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }

    let parsed: FfprobeJson = serde_json::from_slice(&out.stdout)?;
    let vs = parsed
        .streams
        .unwrap_or_default()
        .into_iter()
        .next()
        .ok_or_else(|| EngineError::ProbeFailed("Missing video stream".to_string()))?;

    let frames = vs
        .nb_read_frames
        .as_deref()
        .or(vs.nb_frames.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| EngineError::ProbeFailed("Could not read frame count".to_string()))?;

    let duration = parsed
        .format
        .and_then(|f| f.duration)
        .or(vs.duration)
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    Ok((frames, duration))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_open_gop_rasl_frames() {
        // Keyframe at 2.000 followed by leading B-frame with pts=1.966667 < 2.000
        let csv = "\
0.000000,0.000000,K__\n\
0.033333,0.033333,___\n\
2.000000,1.866667,K__\n\
1.966667,1.900000,___\n\
1.933333,1.933333,___\n\
2.033333,2.000000,___\n";
        let (open_gop, is_vfr, keyframes, splits, _) = analyze_video_packets(csv, 30.0, 30.0, 4.0);
        assert!(open_gop);
        assert!(!is_vfr);
        assert_eq!(keyframes, vec![0.0, 2.0]);
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].expected_frames, 6);
    }

    #[test]
    fn detects_vfr_and_builds_monotonic_pts_90k() {
        // Mix of 24fps (0.041667) and 60fps (0.016667)
        let csv = "\
0.000000,0.000000,K__\n\
0.041667,0.041667,___\n\
0.083333,0.083333,___\n\
0.125000,0.125000,___\n\
0.141667,0.141667,___\n\
0.158333,0.158333,___\n\
0.175000,0.175000,___\n";
        let (open_gop, is_vfr, _, _, pts_90k) = analyze_video_packets(csv, 60.0, 37.84, 6.0);
        assert!(!open_gop);
        assert!(is_vfr);
        let pts = pts_90k.expect("pts_90k present for VFR");
        assert_eq!(pts.len(), 7);
        assert_eq!(pts[0], 0);
        assert_eq!(pts[1], 3750);
        for w in pts.windows(2) {
            assert!(w[1] > w[0]);
        }
    }

    #[test]
    fn display_dims_swap_on_90_and_minus_90_rotation() {
        assert_eq!(display_dimensions(1280, 720, 0), (1280, 720));
        assert_eq!(display_dimensions(1280, 720, 90), (720, 1280));
        assert_eq!(display_dimensions(1280, 720, -90), (720, 1280));
        assert_eq!(display_dimensions(1280, 720, 180), (1280, 720));
    }
}
