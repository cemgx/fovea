use crate::engine::discovery::{probe_engine_status, EngineStatus};
use crate::engine::models::resolve_ncnn_models_dir;
use crate::engine::planner::round_even;
use crate::engine::probe::display_dimensions;
use crate::engine::process::{command_no_window, terminate_process};
use crate::engine::{EngineError, EngineResult, MediaType, TargetPreset};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, UNIX_EPOCH};

/// Per-request cancellation handle tracking the currently running preview child PID.
#[derive(Debug, Default)]
pub struct PreviewCancelToken {
    cancelled: AtomicBool,
    active_pid: AtomicU32,
}

impl PreviewCancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let pid = self.active_pid.load(Ordering::SeqCst);
        if pid != 0 {
            let _ = terminate_process(pid);
        }
    }

    fn set_pid(&self, pid: Option<u32>) {
        self.active_pid.store(pid.unwrap_or(0), Ordering::SeqCst);
    }
}

/// Thread-safe manager for active single-frame / 3-model preview processes.
#[derive(Clone, Default)]
pub struct PreviewController {
    active: Arc<Mutex<Option<Arc<PreviewCancelToken>>>>,
}

impl PreviewController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin a new preview session, cancelling any previously running preview first.
    pub fn start_session(&self) -> Arc<PreviewCancelToken> {
        let token = Arc::new(PreviewCancelToken::new());
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = guard.take() {
            prev.cancel();
        }
        *guard = Some(token.clone());
        token
    }

    /// Immediately cancel the active preview session and kill any running child process.
    pub fn cancel_active(&self) -> bool {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tok) = guard.take() {
            tok.cancel();
            true
        } else {
            false
        }
    }

    /// Clear the active slot if it still points to `token`.
    pub fn finish_session(&self, token: &Arc<PreviewCancelToken>) {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().map_or(false, |t| Arc::ptr_eq(t, token)) {
            *guard = None;
        }
    }
}

fn check_cancelled(cancel: Option<&PreviewCancelToken>) -> EngineResult<()> {
    if cancel.map_or(false, |c| c.is_cancelled()) {
        Err(EngineError::Cancelled)
    } else {
        Ok(())
    }
}

/// Spawn a command with piped stdout/stderr, track its PID on `cancel`, and abort immediately
/// if `cancel_active()` is invoked while running.
fn run_cancellable_command(
    cmd: &mut Command,
    cancel: Option<&PreviewCancelToken>,
) -> EngineResult<Output> {
    check_cancelled(cancel)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(tok) = cancel {
        tok.set_pid(Some(child.id()));
        if tok.is_cancelled() {
            let _ = terminate_process(child.id());
        }
    }

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    let status = child.wait()?;
    if let Some(tok) = cancel {
        tok.set_pid(None);
    }

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    check_cancelled(cancel)?;

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub before_path: String,
    pub after_path: String,
    pub width: u32,
    pub height: u32,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCompareItem {
    pub model: String,
    pub label: String,
    pub before_path: String,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub elapsed_ms: u64,
}

pub const COMPARE_MODELS: [(&str, &str); 3] = [
    ("realesrgan-x4plus", "Real-ESRGAN x4+ (Photo / General)"),
    ("realesrgan-x4plus-anime", "Real-ESRGAN x4+ Anime"),
    ("realesr-animevideov3-x4", "Real-ESRGAN Fast v3 (4x)"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct PreviewPlan {
    pub media_type: MediaType,
    pub display_width: u32,
    pub display_height: u32,
    pub target_width: u32,
    pub target_height: u32,
    pub scale_ratio: f64,
    pub ncnn_model: String,
    pub model_native_scale: u32,
    pub output_scale: u32,
    pub needs_lanczos_resize: bool,
    pub rotation_filter: Option<&'static str>,
}

pub fn default_preview_cache_dir() -> PathBuf {
    crate::db::Database::default_app_data_dir()
        .join("cache")
        .join("previews")
}

/// Map Display Matrix rotation degrees to an FFmpeg video filter when `-noautorotate` is set,
/// so the extracted single-frame PNG matches the user-visible display orientation.
pub fn preview_rotation_filter(rotation: i32) -> Option<&'static str> {
    match rotation.rem_euclid(360) {
        90 => Some("transpose=2"),      // 90° CCW
        180 => Some("hflip,vflip"),     // 180°
        270 => Some("transpose=1"),     // -90° / 270° = 90° CW
        _ => None,
    }
}

/// Resolve a requested video or photo model name to a matching BSD-3-Clause ncnn model
/// compatible with `upscayl-bin` (`(model_name, native_z_scale, output_s_scale)`).
pub fn resolve_preview_ncnn_model(requested_model: &str, scale_ratio: f64) -> (String, u32, u32) {
    let m = requested_model.trim().to_ascii_lowercase();
    let desired_s: u32 = if scale_ratio <= 2.0 + 1e-6 {
        2
    } else if scale_ratio <= 3.0 + 1e-6 {
        3
    } else {
        4
    };

    match m.as_str() {
        "realesrgan-plus" | "realesrgan-x4plus" => ("realesrgan-x4plus".to_string(), 4, desired_s),
        "realesrgan-plus-anime" | "realesrgan-x4plus-anime" => {
            ("realesrgan-x4plus-anime".to_string(), 4, desired_s)
        }
        "realesr-animevideov3-x2" => ("realesr-animevideov3-x2".to_string(), 2, 2),
        "realesr-animevideov3-x3" => ("realesr-animevideov3-x3".to_string(), 3, 3),
        "realesr-animevideov3-x4" => ("realesr-animevideov3-x4".to_string(), 4, 4),
        "realesr-animevideov3" | "realcugan" | "realcugan-se" | "realcugan-pro"
        | "realcugan-nose" | "models-se" | "models-pro" | "models-nose" => {
            let name = format!("realesr-animevideov3-x{desired_s}");
            (name, desired_s, desired_s)
        }
        other if !other.is_empty() => (other.to_string(), 4, desired_s),
        _ => {
            let name = format!("realesr-animevideov3-x{desired_s}");
            (name, desired_s, desired_s)
        }
    }
}

/// Verify that the resolved ncnn model exists in `models_dir`; otherwise fall back to
/// an installed BSD-3 model in `models_dir`.
fn verify_or_fallback_ncnn_model(
    models_dir: &Path,
    model: String,
    native_z: u32,
    out_s: u32,
) -> EngineResult<(String, u32, u32)> {
    let has_pair = |name: &str| {
        models_dir.join(format!("{name}.param")).is_file()
            && models_dir.join(format!("{name}.bin")).is_file()
    };

    if has_pair(&model) {
        return Ok((model, native_z, out_s));
    }

    let fallbacks = [
        ("realesr-animevideov3-x2", 2, 2),
        ("realesr-animevideov3-x3", 3, 3),
        ("realesr-animevideov3-x4", 4, 4),
        ("realesrgan-x4plus", 4, out_s),
        ("realesrgan-x4plus-anime", 4, out_s),
    ];
    for (name, z, s) in fallbacks {
        if has_pair(name) {
            return Ok((name.to_string(), z, s));
        }
    }

    Err(EngineError::ToolNotFound(format!(
        "No ncnn preview model found in {}",
        models_dir.display()
    )))
}

/// Pure, unit-testable planner for single-frame preview geometry & model selection.
pub fn plan_preview(
    media_type: MediaType,
    coded_w: u32,
    coded_h: u32,
    rotation: i32,
    target_preset: TargetPreset,
    model: &str,
) -> EngineResult<PreviewPlan> {
    if coded_w == 0 || coded_h == 0 {
        return Err(EngineError::InvalidPlan(
            "Source dimensions must be non-zero".to_string(),
        ));
    }

    let (disp_w, disp_h) = display_dimensions(coded_w, coded_h, rotation);
    let source_short_edge = disp_w.min(disp_h);
    let target_short = target_preset.short_edge();

    if target_short <= source_short_edge {
        return Err(EngineError::InvalidPlan(format!(
            "Target {} ({}px short edge) is not larger than source short edge ({}px)",
            target_preset.label(),
            target_short,
            source_short_edge
        )));
    }

    let scale_ratio = target_short as f64 / source_short_edge.max(1) as f64;
    let target_width = round_even((disp_w as f64 * scale_ratio).round() as u32);
    let target_height = round_even((disp_h as f64 * scale_ratio).round() as u32);

    let (ncnn_model, model_native_scale, output_scale) =
        resolve_preview_ncnn_model(model, scale_ratio);

    let raw_w = disp_w.saturating_mul(output_scale);
    let raw_h = disp_h.saturating_mul(output_scale);
    let needs_lanczos_resize = raw_w != target_width || raw_h != target_height;
    let rotation_filter = if media_type == MediaType::Video {
        preview_rotation_filter(rotation)
    } else {
        None
    };

    Ok(PreviewPlan {
        media_type,
        display_width: disp_w,
        display_height: disp_h,
        target_width,
        target_height,
        scale_ratio,
        ncnn_model,
        model_native_scale,
        output_scale,
        needs_lanczos_resize,
        rotation_filter,
    })
}

#[derive(Debug, Deserialize)]
struct FastProbeJson {
    format: Option<FastProbeFormat>,
    streams: Option<Vec<FastProbeStream>>,
}

#[derive(Debug, Deserialize)]
struct FastProbeFormat {
    format_name: Option<String>,
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FastProbeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
    tags: Option<serde_json::Value>,
    side_data_list: Option<Vec<serde_json::Value>>,
}

fn is_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "avif" | "jfif"
            )
        })
        .unwrap_or(false)
}

fn is_upscayl_native_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or(false)
}

fn extract_stream_rotation(stream: &FastProbeStream) -> i32 {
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

/// Fast metadata-only probe (avoids full packet/frame scan so preview starts instantaneously).
fn fast_probe_for_preview(
    ffprobe: &Path,
    path: &Path,
) -> EngineResult<(MediaType, u32, u32, i32, f64)> {
    let out = command_no_window(ffprobe)
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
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

    let parsed: FastProbeJson = serde_json::from_slice(&out.stdout)?;
    let streams = parsed.streams.unwrap_or_default();
    let vs = streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"))
        .ok_or_else(|| EngineError::ProbeFailed("No video or image stream found".to_string()))?;

    let w = vs.width.unwrap_or(0);
    let h = vs.height.unwrap_or(0);
    let rot = extract_stream_rotation(vs);
    let dur = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .or(vs.duration.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let fmt_name = parsed
        .format
        .as_ref()
        .and_then(|f| f.format_name.as_deref())
        .unwrap_or("");
    let has_audio = streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));
    let fmt_is_image = fmt_name.contains("image2")
        || fmt_name.contains("_pipe")
        || fmt_name == "bmp"
        || fmt_name == "png"
        || fmt_name == "webp";

    let media_type = if is_image_ext(path) || (fmt_is_image && !has_audio && dur <= 0.1) {
        MediaType::Image
    } else {
        MediaType::Video
    };

    Ok((media_type, w, h, rot, dur))
}

fn extract_video_frame_png(
    ffmpeg: &Path,
    input: &Path,
    ts_secs: f64,
    rotation_filter: Option<&str>,
    out_png: &Path,
    cancel: Option<&PreviewCancelToken>,
) -> EngineResult<()> {
    let run_extract = |seek: f64| -> EngineResult<bool> {
        check_cancelled(cancel)?;
        let mut cmd = command_no_window(ffmpeg);
        cmd.args(["-hide_banner", "-v", "error", "-y", "-noautorotate"]);
        if seek > 0.0 {
            cmd.args(["-ss", &format!("{seek:.3}")]);
        }
        cmd.arg("-i").arg(input);
        if let Some(vf) = rotation_filter {
            cmd.args(["-vf", vf]);
        }
        cmd.args(["-frames:v", "1", "-f", "image2"]).arg(out_png);
        let out = run_cancellable_command(&mut cmd, cancel)?;
        Ok(out.status.success() && out_png.is_file())
    };

    if run_extract(ts_secs)? {
        return Ok(());
    }
    if ts_secs > 0.0 && run_extract(0.0)? {
        return Ok(());
    }
    Err(EngineError::ProcessFailed(format!(
        "Failed to extract video frame at {ts_secs:.2}s from {}",
        input.display()
    )))
}

/// Generate a single-frame Before/After preview using `ffmpeg` + `upscayl-bin` + optional Lanczos resize.
pub fn generate_single_frame_preview_impl(
    path: &Path,
    timestamp_secs: f64,
    target_preset: &str,
    model: &str,
    device_index_override: Option<u32>,
    cache_dir_override: Option<&Path>,
) -> EngineResult<PreviewResult> {
    generate_single_frame_preview_with_cancel(
        path,
        timestamp_secs,
        target_preset,
        model,
        device_index_override,
        cache_dir_override,
        None,
    )
}

pub fn generate_single_frame_preview_with_cancel(
    path: &Path,
    timestamp_secs: f64,
    target_preset: &str,
    model: &str,
    device_index_override: Option<u32>,
    cache_dir_override: Option<&Path>,
    cancel: Option<&PreviewCancelToken>,
) -> EngineResult<PreviewResult> {
    check_cancelled(cancel)?;
    let started = Instant::now();
    if !path.is_file() {
        return Err(EngineError::NotFound(format!(
            "File does not exist: {}",
            path.display()
        )));
    }

    let status: EngineStatus = probe_engine_status()?;
    let ffmpeg = status
        .tools
        .ffmpeg
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }.to_string())
        })?;
    let ffprobe = status
        .tools
        .ffprobe
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }.to_string())
        })?;
    let upscayl = status
        .tools
        .upscayl_bin
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(
                if cfg!(windows) { "upscayl-bin.exe" } else { "upscayl-bin" }.to_string(),
            )
        })?;
    let models_dir = status
        .tools
        .models_dir
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("ncnn models directory".to_string()))?;

    let preset = TargetPreset::from_label(target_preset)?;
    let (media_type, coded_w, coded_h, rotation, duration_secs) =
        fast_probe_for_preview(ffprobe, path)?;
    let plan = plan_preview(media_type, coded_w, coded_h, rotation, preset, model)?;
    let effective_models_dir = resolve_ncnn_models_dir(models_dir, &plan.ncnn_model);
    let (ncnn_model, native_z, out_s) = verify_or_fallback_ncnn_model(
        &effective_models_dir,
        plan.ncnn_model.clone(),
        plan.model_native_scale,
        plan.output_scale,
    )?;

    let cache_dir = cache_dir_override
        .map(|p| p.to_path_buf())
        .unwrap_or_else(default_preview_cache_dir);
    std::fs::create_dir_all(&cache_dir)?;

    let clamped_ts = if media_type == MediaType::Video && duration_secs > 0.05 {
        timestamp_secs.clamp(0.0, (duration_secs - 0.05).max(0.0))
    } else {
        0.0
    };

    // Build deterministic cache key so repeated previews of the same frame & settings are instant
    let meta = std::fs::metadata(path)?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let ts_ms = (clamped_ts * 1000.0).round() as u64;
    let key_input = format!(
        "{}|{}|{}|{}|{}|{}|{}x{}",
        path.to_string_lossy(),
        meta.len(),
        mtime_ns,
        ts_ms,
        preset.label(),
        ncnn_model,
        plan.target_width,
        plan.target_height
    );
    let hash = blake3::hash(key_input.as_bytes()).to_hex();
    let prefix = &hash[..16];

    let before_path = match media_type {
        MediaType::Video => {
            let p = cache_dir.join(format!("before_{prefix}.png"));
            if !p.is_file() {
                let tmp = cache_dir.join(format!("before_{prefix}.tmp.png"));
                if let Err(e) =
                    extract_video_frame_png(ffmpeg, path, clamped_ts, plan.rotation_filter, &tmp, cancel)
                {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                let _ = std::fs::rename(&tmp, &p);
            }
            p
        }
        MediaType::Image => {
            if is_upscayl_native_image_ext(path) {
                path.to_path_buf()
            } else {
                // Convert uncommon image formats (BMP/TIFF/AVIF) to PNG for upscayl-bin
                let p = cache_dir.join(format!("before_{prefix}.png"));
                if !p.is_file() {
                    let mut cmd = command_no_window(ffmpeg);
                    cmd.args(["-hide_banner", "-v", "error", "-y", "-i"])
                        .arg(path)
                        .args(["-frames:v", "1"])
                        .arg(&p);
                    let out = match run_cancellable_command(&mut cmd, cancel) {
                        Ok(o) => o,
                        Err(e) => {
                            let _ = std::fs::remove_file(&p);
                            return Err(e);
                        }
                    };
                    if !out.status.success() || !p.is_file() {
                        let _ = std::fs::remove_file(&p);
                        return Err(EngineError::ProcessFailed(
                            "Failed to convert input image for preview".to_string(),
                        ));
                    }
                }
                p
            }
        }
    };

    check_cancelled(cancel)?;
    let after_path = cache_dir.join(format!("after_{prefix}.png"));
    if after_path.is_file() {
        return Ok(PreviewResult {
            before_path: before_path.to_string_lossy().into_owned(),
            after_path: after_path.to_string_lossy().into_owned(),
            width: plan.target_width,
            height: plan.target_height,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }

    let raw_up_path = cache_dir.join(format!("raw_{prefix}.png"));
    let device_idx = device_index_override.unwrap_or(status.default_device_index);

    let mut up_cmd = command_no_window(upscayl);
    up_cmd
        .arg("-i")
        .arg(&before_path)
        .arg("-o")
        .arg(&raw_up_path)
        .arg("-m")
        .arg(&effective_models_dir)
        .args([
            "-n",
            &ncnn_model,
            "-z",
            &native_z.to_string(),
            "-s",
            &out_s.to_string(),
            "-g",
            &device_idx.to_string(),
            "-f",
            "png",
        ]);
    let up_out = match run_cancellable_command(&mut up_cmd, cancel) {
        Ok(o) => o,
        Err(e) => {
            let _ = std::fs::remove_file(&raw_up_path);
            return Err(e);
        }
    };

    if !up_out.status.success() || !raw_up_path.is_file() {
        let stderr = String::from_utf8_lossy(&up_out.stderr);
        let _ = std::fs::remove_file(&raw_up_path);
        return Err(EngineError::ProcessFailed(format!(
            "upscayl-bin preview failed: {}",
            stderr.trim()
        )));
    }

    if plan.needs_lanczos_resize {
        let after_tmp = cache_dir.join(format!("after_{prefix}.tmp.png"));
        let vf = format!("scale={}:{}:flags=lanczos", plan.target_width, plan.target_height);
        let mut resize_cmd = command_no_window(ffmpeg);
        resize_cmd
            .args(["-hide_banner", "-v", "error", "-y", "-i"])
            .arg(&raw_up_path)
            .args(["-vf", &vf, "-frames:v", "1"])
            .arg(&after_tmp);
        let resize_out = match run_cancellable_command(&mut resize_cmd, cancel) {
            Ok(o) => o,
            Err(e) => {
                let _ = std::fs::remove_file(&raw_up_path);
                let _ = std::fs::remove_file(&after_tmp);
                return Err(e);
            }
        };
        let _ = std::fs::remove_file(&raw_up_path);

        if !resize_out.status.success() || !after_tmp.is_file() {
            let _ = std::fs::remove_file(&after_tmp);
            return Err(EngineError::ProcessFailed(format!(
                "FFmpeg Lanczos preview resize failed: {}",
                String::from_utf8_lossy(&resize_out.stderr).trim()
            )));
        }
        std::fs::rename(&after_tmp, &after_path)?;
    } else {
        std::fs::rename(&raw_up_path, &after_path)?;
    }

    Ok(PreviewResult {
        before_path: before_path.to_string_lossy().into_owned(),
        after_path: after_path.to_string_lossy().into_owned(),
        width: plan.target_width,
        height: plan.target_height,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// Extract 1 frame and upscale it with 3 bundled BSD-3 models for side-by-side comparison.
pub fn compare_models_frame_impl(
    path: &Path,
    timestamp_secs: f64,
    target_preset: &str,
    device_index_override: Option<u32>,
    cache_dir_override: Option<&Path>,
) -> EngineResult<Vec<ModelCompareItem>> {
    compare_models_frame_with_cancel(
        path,
        timestamp_secs,
        target_preset,
        device_index_override,
        cache_dir_override,
        None,
    )
}

pub fn compare_models_frame_with_cancel(
    path: &Path,
    timestamp_secs: f64,
    target_preset: &str,
    device_index_override: Option<u32>,
    cache_dir_override: Option<&Path>,
    cancel: Option<&PreviewCancelToken>,
) -> EngineResult<Vec<ModelCompareItem>> {
    let mut items = Vec::with_capacity(COMPARE_MODELS.len());
    for (model_id, label) in COMPARE_MODELS {
        check_cancelled(cancel)?;
        let preview = generate_single_frame_preview_with_cancel(
            path,
            timestamp_secs,
            target_preset,
            model_id,
            device_index_override,
            cache_dir_override,
            cancel,
        )?;
        items.push(ModelCompareItem {
            model: model_id.to_string(),
            label: label.to_string(),
            before_path: preview.before_path,
            image_path: preview.after_path,
            width: preview.width,
            height: preview.height,
            elapsed_ms: preview.elapsed_ms,
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_video_and_photo_models_to_bsd3_ncnn_models() {
        assert_eq!(
            resolve_preview_ncnn_model("realesr-animevideov3", 1.5),
            ("realesr-animevideov3-x2".to_string(), 2, 2)
        );
        assert_eq!(
            resolve_preview_ncnn_model("realesr-animevideov3", 3.0),
            ("realesr-animevideov3-x3".to_string(), 3, 3)
        );
        assert_eq!(
            resolve_preview_ncnn_model("realesrgan-plus", 2.0),
            ("realesrgan-x4plus".to_string(), 4, 2)
        );
        assert_eq!(
            resolve_preview_ncnn_model("realesrgan-plus-anime", 4.0),
            ("realesrgan-x4plus-anime".to_string(), 4, 4)
        );
        assert_eq!(
            resolve_preview_ncnn_model("realesrgan-x4plus", 2.0),
            ("realesrgan-x4plus".to_string(), 4, 2)
        );
    }

    #[test]
    fn plans_preview_geometry_with_rotation_and_even_rounding() {
        // Landscape coded 1280x720 with -90 rotation -> display 720x1280 portrait -> 1080p target 1080x1920
        let plan = plan_preview(
            MediaType::Video,
            1280,
            720,
            -90,
            TargetPreset::P1080,
            "realesr-animevideov3",
        )
        .unwrap();
        assert_eq!(plan.display_width, 720);
        assert_eq!(plan.display_height, 1280);
        assert_eq!(plan.target_width, 1080);
        assert_eq!(plan.target_height, 1920);
        assert_eq!(plan.ncnn_model, "realesr-animevideov3-x2");
        assert!(plan.needs_lanczos_resize);
        assert_eq!(plan.rotation_filter, Some("transpose=1"));

        // Odd 853x480 image to 720p -> even 1280x720
        let odd = plan_preview(
            MediaType::Image,
            853,
            480,
            0,
            TargetPreset::P720,
            "realesrgan-x4plus",
        )
        .unwrap();
        assert_eq!(odd.target_width, 1280);
        assert_eq!(odd.target_height, 720);
        assert_eq!(odd.target_width % 2, 0);
        assert_eq!(odd.target_height % 2, 0);
        assert!(odd.rotation_filter.is_none());
    }

    #[test]
    fn rejects_preview_target_not_larger_than_source() {
        let err = plan_preview(
            MediaType::Video,
            1920,
            1080,
            0,
            TargetPreset::P1080,
            "realesr-animevideov3",
        )
        .unwrap_err();
        assert!(err.to_string().contains("not larger than source"));
    }

    #[test]
    fn preview_result_serializes_with_camel_case_fields() {
        let r = PreviewResult {
            before_path: r"C:\cache\before.png".to_string(),
            after_path: r"C:\cache\after.png".to_string(),
            width: 1920,
            height: 1080,
            elapsed_ms: 1420,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["beforePath"], r"C:\cache\before.png");
        assert_eq!(v["afterPath"], r"C:\cache\after.png");
        assert_eq!(v["width"], 1920);
        assert_eq!(v["height"], 1080);
        assert_eq!(v["elapsedMs"], 1420);
    }

    #[test]
    fn model_compare_item_serializes_with_camel_case_fields() {
        let item = ModelCompareItem {
            model: "realesrgan-x4plus".to_string(),
            label: "Real-ESRGAN x4+".to_string(),
            before_path: r"C:\cache\before.png".to_string(),
            image_path: r"C:\cache\after.png".to_string(),
            width: 1920,
            height: 1080,
            elapsed_ms: 850,
        };
        let v = serde_json::to_value(&item).unwrap();
        assert_eq!(v["model"], "realesrgan-x4plus");
        assert_eq!(v["label"], "Real-ESRGAN x4+");
        assert_eq!(v["beforePath"], r"C:\cache\before.png");
        assert_eq!(v["imagePath"], r"C:\cache\after.png");
        assert_eq!(v["elapsedMs"], 850);
    }
}
