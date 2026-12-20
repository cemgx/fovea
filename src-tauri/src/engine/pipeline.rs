use crate::db::{Database, JobRecord, JobSegmentRecord};
use crate::engine::discovery::ToolPaths;
use crate::engine::eta::{
    fallback_ms_per_megapixel, EtaEstimator, JobProgressEvent,
};
use crate::engine::integrity::{
    blake3_file, compute_source_fingerprint, compute_stream_hash, fsync_and_atomic_rename,
    run_four_check_gate_with_tolerance, verify_source_fingerprint, FinalGateReport,
    SourceFingerprint,
};
use crate::engine::logger;
use crate::engine::models::resolve_ncnn_models_dir;
use crate::engine::output::part_path_for;
#[cfg(not(target_os = "macos"))]
use crate::engine::parser::{is_video2x_exit_acceptable, Video2xEvent, Video2xStreamParser};
use crate::engine::parser::{parse_upscayl_line, UpscaylEvent};
use crate::engine::probe::{probe_frame_count_and_duration, probe_media, SegmentSplit};
use crate::engine::process::{command_no_window, tokio_command_with_priority};
use crate::engine::vfr::restamp_mp4_vfr;
use crate::engine::{EngineError, EngineResult, MediaType, PipelineStage};
use chrono::Utc;
#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;
#[cfg(not(target_os = "macos"))]
use tokio::io::AsyncReadExt;
use tokio::io::{AsyncBufReadExt, BufReader};

pub type ProgressCallback = Arc<dyn Fn(JobProgressEvent) + Send + Sync>;
pub type TempProvider = Arc<dyn Fn() -> Option<u32> + Send + Sync>;

/// Shared runtime control flags for the currently executing job.
#[derive(Debug, Default)]
pub struct JobControl {
    pub active_pid: AtomicU32,
    pub cancelled: AtomicBool,
    pub pause_after_segment: AtomicBool,
    pub suspended: AtomicBool,
}

impl JobControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn should_pause_after_segment(&self) -> bool {
        self.pause_after_segment.load(Ordering::SeqCst)
    }

    pub fn set_pid(&self, pid: Option<u32>) {
        self.active_pid.store(pid.unwrap_or(0), Ordering::SeqCst);
    }

    pub fn get_pid(&self) -> Option<u32> {
        let p = self.active_pid.load(Ordering::SeqCst);
        if p == 0 {
            None
        } else {
            Some(p)
        }
    }
}

#[derive(Debug, Clone)]
pub struct PipelineCompletion {
    pub output_path: PathBuf,
    pub output_blake3: String,
    pub output_file_size: u64,
    pub elapsed_secs: f64,
    pub final_gate: Option<FinalGateReport>,
}

fn default_work_root() -> PathBuf {
    crate::db::Database::default_app_data_dir().join("work")
}

/// Map Fovea's CQ quality slider (14 = highest quality .. 30 = smaller file) to
/// Apple VideoToolbox's inverted `-q:v` quality scale (1..=100, higher = better).
pub fn videotoolbox_qv_from_cq(quality_cq: u32) -> u32 {
    let clamped = quality_cq.clamp(10, 40);
    (115u32.saturating_sub((clamped * 5) / 2)).clamp(35, 90)
}

/// Map a Video2X / Fovea video model name + requested integer scale to the matching
/// BSD-3 ncnn model tuple `(ncnn_model_name, native_z_scale, output_s_scale)` for `upscayl-bin`.
pub fn map_video_model_to_ncnn(model: &str, scale_factor: u32) -> (String, u32, u32) {
    let m = model.trim().to_ascii_lowercase();
    let s = scale_factor.clamp(2, 4);
    match m.as_str() {
        "realesrgan-plus" | "realesrgan-x4plus" => ("realesrgan-x4plus".to_string(), 4, s),
        "realesrgan-plus-anime" | "realesrgan-x4plus-anime" => {
            ("realesrgan-x4plus-anime".to_string(), 4, s)
        }
        "realesr-animevideov3-x2" => ("realesr-animevideov3-x2".to_string(), 2, 2),
        "realesr-animevideov3-x3" => ("realesr-animevideov3-x3".to_string(), 3, 3),
        "realesr-animevideov3-x4" => ("realesr-animevideov3-x4".to_string(), 4, 4),
        "realesr-animevideov3" | "realcugan" | "realcugan-se" | "realcugan-pro"
        | "realcugan-nose" | "models-se" | "models-pro" | "models-nose" => {
            (format!("realesr-animevideov3-x{s}"), s, s)
        }
        other if !other.is_empty() => (other.to_string(), 4, s),
        _ => (format!("realesr-animevideov3-x{s}"), s, s),
    }
}

fn encoder_args_for_ffmpeg(codec: &str, quality_cq: u32) -> Vec<String> {
    match codec {
        "hevc_videotoolbox" => vec![
            "-c:v".into(),
            "hevc_videotoolbox".into(),
            "-q:v".into(),
            videotoolbox_qv_from_cq(quality_cq).to_string(),
            "-tag:v".into(),
            "hvc1".into(),
        ],
        "h264_videotoolbox" => vec![
            "-c:v".into(),
            "h264_videotoolbox".into(),
            "-q:v".into(),
            videotoolbox_qv_from_cq(quality_cq).to_string(),
        ],
        "hevc_nvenc" | "h264_nvenc" => vec![
            "-c:v".into(),
            codec.into(),
            "-preset".into(),
            "p4".into(),
            "-cq".into(),
            quality_cq.to_string(),
        ],
        "hevc_amf" | "h264_amf" => vec![
            "-c:v".into(),
            codec.into(),
            "-quality".into(),
            "balanced".into(),
            "-qp_i".into(),
            quality_cq.to_string(),
            "-qp_p".into(),
            quality_cq.to_string(),
        ],
        "hevc_qsv" | "h264_qsv" => vec![
            "-c:v".into(),
            codec.into(),
            "-global_quality".into(),
            quality_cq.to_string(),
        ],
        "libx265" | "libx264" => vec![
            "-c:v".into(),
            codec.into(),
            "-preset".into(),
            "medium".into(),
            "-crf".into(),
            quality_cq.to_string(),
        ],
        _ => vec![
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "medium".into(),
            "-crf".into(),
            quality_cq.to_string(),
        ],
    }
}

#[cfg(not(target_os = "macos"))]
fn video2x_encoder_extra_args(codec: &str, quality_cq: u32) -> Vec<String> {
    match codec {
        "hevc_nvenc" | "h264_nvenc" => vec![
            "-c".into(),
            codec.into(),
            "-e".into(),
            "preset=p4".into(),
            "-e".into(),
            format!("cq={quality_cq}"),
        ],
        "libx265" | "libx264" => vec![
            "-c".into(),
            codec.into(),
            "-e".into(),
            "preset=medium".into(),
            "-e".into(),
            format!("crf={quality_cq}"),
        ],
        other => vec!["-c".into(), other.into()],
    }
}

/// Normalize denoise level string (`"off" | "light" | "medium" | "strong"`) to numeric index `0..=3`.
pub fn denoise_level_index(level: Option<&str>) -> u32 {
    match level.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("light") | Some("low") | Some("1") => 1,
        Some("medium") | Some("2") => 2,
        Some("strong") | Some("high") | Some("3") => 3,
        _ => 0,
    }
}

/// FFmpeg lightweight deblock + hqdn3d pre-filter chain for compressed clips / photos.
pub fn ffmpeg_denoise_filter(level: Option<&str>) -> Option<&'static str> {
    match denoise_level_index(level) {
        1 => Some("deblock=filter=weak:block=4,hqdn3d=1.5:1.5:3:3"),
        2 => Some("deblock=filter=weak:block=4,hqdn3d=3:3:6:6"),
        3 => Some("deblock=filter=strong:block=4,hqdn3d=5:5:9:9"),
        _ => None,
    }
}

/// Expected frame count range after RIFE interpolation.
/// For `mul <= 1`, frame count is strictly exact (`src_frames..=src_frames`).
/// For `mul >= 2`, Video2X RIFE interpolates at `r_frame_rate * mul` over segment duration
/// and may skip/adjust frames on slight FPS drift (`avg_frame_rate != r_frame_rate`) or scene cuts,
/// so we allow ±5% (min `4 * mul` frames) while never dropping below `src_frames`.
pub fn expected_rife_frame_range(src_frames: u64, mul: u32) -> (u64, u64) {
    if mul <= 1 {
        return (src_frames, src_frames);
    }
    let nominal = src_frames.saturating_mul(mul as u64);
    let slack = (nominal / 20).max((mul as u64) * 4);
    let min_frames = nominal.saturating_sub(slack).max(src_frames);
    let max_frames = nominal.saturating_add(slack);
    (min_frames, max_frames)
}

/// Validate a committed segment's output frame count and duration.
/// - Without RIFE (`rife_mul == None`): requires 100% exact frame count (`actual == expected`).
/// - With RIFE (`Some(mul)`): accepts frames within `expected_rife_frame_range`, OR (for VFR /
///   phone FPS-drift clips) any output with `actual_frames >= expected_src_frames` whose duration
///   matches `seg_duration_secs` within tolerance.
pub fn validate_segment_output(
    seg_index: usize,
    expected_src_frames: u64,
    seg_duration_secs: f64,
    src_fps: f64,
    actual_frames: u64,
    actual_dur: f64,
    rife_mul: Option<u32>,
) -> EngineResult<()> {
    let mul = rife_mul.unwrap_or(1);
    let (min_exp, max_exp) = expected_rife_frame_range(expected_src_frames, mul);
    if actual_frames >= min_exp && actual_frames <= max_exp {
        return Ok(());
    }

    if mul >= 2 && seg_duration_secs > 0.1 && actual_dur > 0.0 {
        let dur_tol = (3.0 / src_fps.max(1.0)).max(0.35);
        let dur_ok = (actual_dur - seg_duration_secs).abs() <= dur_tol;
        let max_vfr_frames = expected_src_frames
            .saturating_mul(mul as u64)
            .saturating_add((mul as u64) * 16)
            .max((seg_duration_secs * src_fps.max(1.0) * mul as f64 * 1.25).ceil() as u64);
        if dur_ok && actual_frames >= expected_src_frames && actual_frames <= max_vfr_frames {
            return Ok(());
        }
    }

    Err(EngineError::IntegrityFailed(format!(
        "Segment {} frame count mismatch: expected {}..={}, got {} (src_frames={}, dur={:.3}s/{:.3}s, rife={}x)",
        seg_index, min_exp, max_exp, actual_frames, expected_src_frames, actual_dur, seg_duration_secs, mul
    )))
}

#[cfg(not(target_os = "macos"))]
fn video2x_processor_args(job: &JobRecord) -> Vec<String> {
    match job.processor.as_str() {
        "realcugan" => {
            let model_name = match job.model.as_str() {
                "realcugan-pro" | "models-pro" => "models-pro",
                "realcugan-nose" | "models-nose" => "models-nose",
                _ => "models-se",
            };
            let noise = denoise_level_index(job.denoise_level.as_deref());
            vec![
                "-p".into(),
                "realcugan".into(),
                "--realcugan-model".into(),
                model_name.into(),
                "-s".into(),
                job.scale_factor.to_string(),
                "-n".into(),
                noise.to_string(),
            ]
        }
        _ => {
            // Default: realesrgan (realesr-animevideov3, realesrgan-plus, realesrgan-plus-anime)
            vec![
                "-p".into(),
                "realesrgan".into(),
                "--realesrgan-model".into(),
                job.model.clone(),
                "-s".into(),
                job.scale_factor.to_string(),
            ]
        }
    }
}

fn emit_progress(
    cb: &ProgressCallback,
    eta: &mut EtaEstimator,
    job_id: &str,
    control: &JobControl,
    force: bool,
    message: Option<String>,
) {
    let now = Instant::now();
    if eta.should_emit(force, now) {
        let ev = eta.snapshot(job_id, control.get_pid(), message);
        cb(ev);
    }
}

/// Execute either the Hybrid Segmented Video Pipeline or the Photo Pipeline for a `JobRecord`.
pub async fn run_job_pipeline(
    db: &Database,
    tools: &ToolPaths,
    job: &JobRecord,
    segment_duration_secs: u32,
    control: Arc<JobControl>,
    on_progress: ProgressCallback,
) -> EngineResult<PipelineCompletion> {
    run_job_pipeline_with_thermal(
        db,
        tools,
        job,
        segment_duration_secs,
        control,
        on_progress,
        None,
    )
    .await
}

/// Execute the pipeline with an optional live GPU temperature callback for Quiet / Thermal Mode.
pub async fn run_job_pipeline_with_thermal(
    db: &Database,
    tools: &ToolPaths,
    job: &JobRecord,
    segment_duration_secs: u32,
    control: Arc<JobControl>,
    on_progress: ProgressCallback,
    temp_provider: Option<TempProvider>,
) -> EngineResult<PipelineCompletion> {
    match job.media_type {
        MediaType::Video => {
            run_video_pipeline(
                db,
                tools,
                job,
                segment_duration_secs,
                control,
                on_progress,
                temp_provider,
            )
            .await
        }
        MediaType::Image => run_photo_pipeline(db, tools, job, control, on_progress).await,
    }
}

#[cfg(target_os = "macos")]
struct DirCleanupGuard(Vec<PathBuf>);

#[cfg(target_os = "macos")]
impl Drop for DirCleanupGuard {
    fn drop(&mut self) {
        for dir in &self.0 {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(target_os = "macos")]
fn count_png_files(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map_or(false, |ext| ext.eq_ignore_ascii_case("png"))
                })
                .count() as u64
        })
        .unwrap_or(0)
}

/// macOS Apple Silicon native segment upscaler:
/// 1. Extracts segment frames to lossless PNGs (`ffmpeg -fps_mode passthrough`)
/// 2. Runs `upscayl-bin` in directory mode on Metal/MoltenVK while polling output PNG count every 250ms
/// 3. Encodes upscaled PNGs to `seg_tmp_out` via `hevc_videotoolbox` (or configured encoder) with
///    optional Lanczos resize & optional `minterpolate` 2x FPS interpolation
/// 4. Immediately cleans up per-segment frame scratch directories via `DirCleanupGuard`
#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
async fn upscale_video_segment_macos(
    upscayl_bin: &Path,
    models_dir: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    job: &JobRecord,
    seg: &JobSegmentRecord,
    seg_in_path: &Path,
    seg_tmp_out: &Path,
    work_dir: &Path,
    use_safe_lossless_stage: bool,
    ffmpeg_pre_denoise: Option<&str>,
    rife_mul: Option<u32>,
    cumulative_frames_done: u64,
    eta: &mut EtaEstimator,
    control: &Arc<JobControl>,
    on_progress: &ProgressCallback,
) -> EngineResult<PathBuf> {
    let frames_in = work_dir.join(format!("seg_{:04}_frames_in", seg.seg_index));
    let frames_out = work_dir.join(format!("seg_{:04}_frames_out", seg.seg_index));
    let _ = std::fs::remove_dir_all(&frames_in);
    let _ = std::fs::remove_dir_all(&frames_out);
    std::fs::create_dir_all(&frames_in)?;
    std::fs::create_dir_all(&frames_out)?;
    let _cleanup = DirCleanupGuard(vec![frames_in.clone(), frames_out.clone()]);

    // Step 1: Extract exact segment frames to lossless PNGs
    let in_pattern = frames_in.join("frame_%06d.png");
    let mut ext_cmd = tokio_command_with_priority(ffmpeg, job.quiet_mode);
    ext_cmd
        .args(["-hide_banner", "-v", "error", "-y", "-noautorotate", "-i"])
        .arg(seg_in_path);
    if !use_safe_lossless_stage {
        if let Some(vf) = ffmpeg_pre_denoise {
            ext_cmd.args(["-vf", vf]);
        }
    }
    ext_cmd
        .args(["-fps_mode", "passthrough", "-start_number", "1"])
        .arg(&in_pattern)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let ext_child = ext_cmd.spawn()?;
    control.set_pid(ext_child.id());
    let ext_out = ext_child.wait_with_output().await?;
    control.set_pid(None);

    if control.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    if !ext_out.status.success() {
        return Err(EngineError::ProcessFailed(format!(
            "FFmpeg frame extraction failed on segment {}: {}",
            seg.seg_index,
            String::from_utf8_lossy(&ext_out.stderr).trim()
        )));
    }

    let extracted_frames = count_png_files(&frames_in);
    if extracted_frames == 0 {
        return Err(EngineError::ProcessFailed(format!(
            "No frames extracted for segment {}",
            seg.seg_index
        )));
    }

    // Step 2: Run upscayl-bin in directory mode on Metal/MoltenVK with 250ms live PNG polling
    let (ncnn_model, native_z, out_s) = map_video_model_to_ncnn(&job.model, job.scale_factor);
    let effective_models_dir = resolve_ncnn_models_dir(models_dir, &ncnn_model);

    let mut up_cmd = tokio_command_with_priority(upscayl_bin, job.quiet_mode);
    up_cmd
        .arg("-i")
        .arg(&frames_in)
        .arg("-o")
        .arg(&frames_out)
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
            &job.device_index.to_string(),
            "-f",
            "png",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut up_child = up_cmd.spawn()?;
    control.set_pid(up_child.id());

    let up_stderr = up_child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut collected = String::new();
        if let Some(err) = up_stderr {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('[') {
                    if !collected.is_empty() {
                        collected.push_str(" | ");
                    }
                    collected.push_str(trimmed);
                }
            }
        }
        collected
    });

    let up_started = Instant::now();
    let mut poll_interval = tokio::time::interval(std::time::Duration::from_millis(250));
    let up_status = loop {
        tokio::select! {
            res = up_child.wait() => {
                break res?;
            }
            _ = poll_interval.tick() => {
                if control.is_cancelled() {
                    let _ = up_child.kill().await;
                    let _ = up_child.wait().await;
                    control.set_pid(None);
                    return Err(EngineError::Cancelled);
                }
                let done_now = count_png_files(&frames_out).min(extracted_frames);
                let elapsed = up_started.elapsed().as_secs_f64();
                let fps_opt = if done_now > 0 && elapsed > 0.2 {
                    Some(done_now as f64 / elapsed)
                } else {
                    None
                };
                let frame_now = cumulative_frames_done + done_now.min(seg.expected_frames);
                eta.update_video_frame(frame_now, fps_opt, Instant::now());
                emit_progress(on_progress, eta, &job.id, control, false, None);
            }
        }
    };

    control.set_pid(None);
    let up_stderr_text = stderr_task.await.unwrap_or_default();

    if control.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    if !up_status.success() {
        return Err(EngineError::ProcessFailed(format!(
            "upscayl-bin failed on segment {} (exit={:?}): {}",
            seg.seg_index,
            up_status.code(),
            up_stderr_text
        )));
    }

    let upscaled_frames = count_png_files(&frames_out);
    if upscaled_frames < extracted_frames {
        return Err(EngineError::IntegrityFailed(format!(
            "upscayl-bin output frame shortfall on segment {}: expected {}, got {}",
            seg.seg_index, extracted_frames, upscaled_frames
        )));
    }

    // Step 3: Encode upscaled PNGs into seg_tmp_out using VideoToolbox (or configured encoder)
    let (_, seg_in_dur) =
        probe_frame_count_and_duration(ffprobe, seg_in_path).unwrap_or((extracted_frames, 0.0));
    let seg_fps = if job.src_is_vfr && seg_in_dur > 0.05 {
        extracted_frames as f64 / seg_in_dur
    } else if job.src_fps > 0.1 {
        job.src_fps
    } else {
        30.0
    };
    let fps_str = format!("{seg_fps:.6}");

    let mut vf_parts: Vec<String> = Vec::new();
    if job.needs_downscale {
        vf_parts.push(format!(
            "scale={}:{}:flags=lanczos",
            job.target_width, job.target_height
        ));
    }
    if let Some(mul) = rife_mul {
        let interp_fps = seg_fps * mul as f64;
        emit_progress(
            on_progress,
            eta,
            &job.id,
            control,
            true,
            Some(format!(
                "Interpolating segment {} ({mul}x FPS, FFmpeg minterpolate)",
                seg.seg_index + 1
            )),
        );
        vf_parts.push(format!(
            "minterpolate=fps={interp_fps:.4}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:vsbmc=1"
        ));
    }

    let out_pattern = frames_out.join("frame_%06d.png");
    let mut enc_cmd = tokio_command_with_priority(ffmpeg, job.quiet_mode);
    enc_cmd
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-framerate",
            &fps_str,
            "-start_number",
            "1",
            "-i",
        ])
        .arg(&out_pattern);
    if !vf_parts.is_empty() {
        enc_cmd.args(["-vf", &vf_parts.join(",")]);
    }
    enc_cmd
        .args(encoder_args_for_ffmpeg(&job.codec, job.quality_cq))
        .args(["-pix_fmt", "yuv420p"]);
    if let Some(mul) = rife_mul {
        let interp_fps = seg_fps * mul as f64;
        enc_cmd.args(["-r", &format!("{interp_fps:.6}")]);
    } else {
        enc_cmd.args(["-fps_mode", "passthrough"]);
    }
    enc_cmd
        .args(["-video_track_timescale", "90000"])
        .arg(seg_tmp_out)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let enc_child = enc_cmd.spawn()?;
    control.set_pid(enc_child.id());
    let enc_out = enc_child.wait_with_output().await?;
    control.set_pid(None);

    if control.is_cancelled() {
        let _ = std::fs::remove_file(seg_tmp_out);
        return Err(EngineError::Cancelled);
    }
    if !enc_out.status.success() || !seg_tmp_out.is_file() {
        let _ = std::fs::remove_file(seg_tmp_out);
        return Err(EngineError::ProcessFailed(format!(
            "FFmpeg segment encode ({}) failed on segment {}: {}",
            job.codec,
            seg.seg_index,
            String::from_utf8_lossy(&enc_out.stderr).trim()
        )));
    }

    Ok(seg_tmp_out.to_path_buf())
}

async fn run_video_pipeline(
    db: &Database,
    tools: &ToolPaths,
    job: &JobRecord,
    segment_duration_secs: u32,
    control: Arc<JobControl>,
    on_progress: ProgressCallback,
    temp_provider: Option<TempProvider>,
) -> EngineResult<PipelineCompletion> {
    #[cfg(not(target_os = "macos"))]
    let video2x = tools
        .video2x
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("video2x.exe".to_string()))?;
    #[cfg(target_os = "macos")]
    let upscayl_bin = tools
        .upscayl_bin
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("upscayl-bin".to_string()))?;
    #[cfg(target_os = "macos")]
    let models_dir = tools
        .models_dir
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("models directory".to_string()))?;

    let ffmpeg = tools
        .ffmpeg
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }.to_string())
        })?;
    let ffprobe = tools
        .ffprobe
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }.to_string())
        })?;

    let input_path = PathBuf::from(&job.input_path);
    let final_output_path = PathBuf::from(&job.output_path);
    let part_output_path = part_path_for(&final_output_path);

    let ms_per_mp = db
        .get_speed_stat(&job.model, job.scale_factor, &job.gpu_name)?
        .map(|s| s.ms_per_megapixel)
        .unwrap_or_else(|| fallback_ms_per_megapixel(MediaType::Video, &job.model, job.scale_factor));

    let mut eta = EtaEstimator::new(
        MediaType::Video,
        job.src_width,
        job.src_height,
        job.src_frames.max(1),
        job.total_segments.max(1),
        ms_per_mp,
    );
    eta.set_stage(PipelineStage::Probe, 0.2);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Verifying source fingerprint and baseline stream hashes".to_string()),
    );

    // 1. Source fingerprint verification (or initial computation)
    let work_dir = job
        .work_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_work_root().join(&job.id));
    let seg_in_dir = work_dir.join("segs_in");
    let seg_up_dir = work_dir.join("segs_up");
    std::fs::create_dir_all(&seg_in_dir)?;
    std::fs::create_dir_all(&seg_up_dir)?;

    let (src_audio_hash, src_sub_hash, pts_90k, splits) = if let Some(ref saved_b3) = job.src_blake3
    {
        let expected = SourceFingerprint {
            blake3: saved_b3.clone(),
            file_size: job.src_file_size,
            mtime_utc_ns: job.src_mtime_ns,
        };
        verify_source_fingerprint(&input_path, &expected)?;

        let a_hash = match &job.src_audio_hash {
            Some(h) => h.clone(),
            None if job.src_audio_streams > 0 => compute_stream_hash(ffmpeg, &input_path, "0:a")?,
            None => String::new(),
        };
        let s_hash = match &job.src_sub_hash {
            Some(h) => h.clone(),
            None if job.src_subtitle_streams > 0 => {
                compute_stream_hash(ffmpeg, &input_path, "0:s")?
            }
            None => String::new(),
        };
        let pts: Option<Vec<i64>> = job
            .src_pts_json
            .as_deref()
            .and_then(|j| serde_json::from_str(j).ok());

        let existing_segs = db.list_segments(&job.id)?;
        let splits: Vec<SegmentSplit> = if !existing_segs.is_empty() {
            existing_segs
                .iter()
                .map(|s| SegmentSplit {
                    seg_index: s.seg_index,
                    start_pts: s.start_pts,
                    end_pts: s.end_pts,
                    expected_frames: s.expected_frames,
                })
                .collect()
        } else {
            let p = probe_media(tools, &input_path, None, segment_duration_secs as f64)?;
            p.segment_splits
        };
        (a_hash, s_hash, pts, splits)
    } else {
        let fp = compute_source_fingerprint(&input_path)?;
        let a_hash = if job.src_audio_streams > 0 {
            compute_stream_hash(ffmpeg, &input_path, "0:a")?
        } else {
            String::new()
        };
        let s_hash = if job.src_subtitle_streams > 0 {
            compute_stream_hash(ffmpeg, &input_path, "0:s")?
        } else {
            String::new()
        };

        let probe = probe_media(tools, &input_path, None, segment_duration_secs as f64)?;
        let splits = if probe.segment_splits.is_empty() {
            vec![SegmentSplit {
                seg_index: 0,
                start_pts: 0.0,
                end_pts: None,
                expected_frames: job.src_frames,
            }]
        } else {
            probe.segment_splits
        };

        db.update_job_source_metadata(
            &job.id,
            &fp.blake3,
            fp.file_size,
            fp.mtime_ns_compat(),
            &a_hash,
            &s_hash,
            &work_dir.to_string_lossy(),
            splits.len(),
        )?;
        (a_hash, s_hash, probe.pts_90k, splits)
    };

    if control.is_cancelled() {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(EngineError::Cancelled);
    }

    // Clean any uncommitted `.tmp.mp4` leftovers from a prior crash
    if let Ok(entries) = std::fs::read_dir(&seg_up_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .map_or(false, |n| n.ends_with(".tmp.mp4"))
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    let ffmpeg_pre_denoise = if job.processor != "realcugan" {
        ffmpeg_denoise_filter(job.denoise_level.as_deref())
    } else {
        None
    };
    let rife_mul = job.interpolate_fps.filter(|&m| m >= 2);
    let use_safe_lossless_stage =
        job.src_has_b_frames > 0 || job.src_is_open_gop || ffmpeg_pre_denoise.is_some();

    eta.set_stage(PipelineStage::Stage, 0.2);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some(if use_safe_lossless_stage {
            "Preparing safe lossless B=0 segment plan".to_string()
        } else {
            "Splitting video via lossless stream-copy".to_string()
        }),
    );

    // 2. Prepare segment table (Fast Path runs `-f segment -c copy` once; Safe Path stages JIT per segment)
    let mut segment_records = db.list_segments(&job.id)?;
    let mut fast_path_inputs: Vec<PathBuf> = Vec::new();

    if !use_safe_lossless_stage {
        // Pure lossless stream-copy split
        let seg_pat = seg_in_dir.join("seg_%04d.mp4");
        let existing_inputs_ok = !segment_records.is_empty()
            && segment_records
                .iter()
                .enumerate()
                .all(|(i, s)| s.status == "committed" || seg_in_dir.join(format!("seg_{i:04}.mp4")).is_file());

        if !existing_inputs_ok {
            let out = command_no_window(ffmpeg)
                .args(["-hide_banner", "-v", "error", "-y", "-i"])
                .arg(&input_path)
                .args([
                    "-map",
                    "0:v:0",
                    "-c",
                    "copy",
                    "-f",
                    "segment",
                    "-segment_time",
                    &segment_duration_secs.to_string(),
                    "-reset_timestamps",
                    "1",
                    "-segment_format_options",
                    "video_track_timescale=90000",
                ])
                .arg(&seg_pat)
                .output()?;

            if !out.status.success() {
                return Err(EngineError::ProcessFailed(format!(
                    "FFmpeg stream-copy segment split failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
        }

        let mut files: Vec<PathBuf> = std::fs::read_dir(&seg_in_dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map_or(false, |n| n.starts_with("seg_") && n.ends_with(".mp4"))
            })
            .collect();
        files.sort();

        if segment_records.is_empty() {
            let now = Utc::now().to_rfc3339();
            for (idx, seg_file) in files.iter().enumerate() {
                let (exp_frames, dur) = probe_frame_count_and_duration(ffprobe, seg_file)?;
                let rec = JobSegmentRecord {
                    job_id: job.id.clone(),
                    seg_index: idx,
                    start_pts: 0.0,
                    end_pts: None,
                    expected_frames: exp_frames,
                    actual_frames: 0,
                    output_path: seg_up_dir
                        .join(format!("seg_{idx:04}.mp4"))
                        .to_string_lossy()
                        .into_owned(),
                    blake3: None,
                    duration_secs: dur,
                    status: "pending".to_string(),
                    updated_at: now.clone(),
                };
                db.upsert_segment(&rec)?;
            }
            segment_records = db.list_segments(&job.id)?;
        }
        fast_path_inputs = files;
    } else if segment_records.is_empty() {
        let now = Utc::now().to_rfc3339();
        for sp in &splits {
            let rec = JobSegmentRecord {
                job_id: job.id.clone(),
                seg_index: sp.seg_index,
                start_pts: sp.start_pts,
                end_pts: sp.end_pts,
                expected_frames: sp.expected_frames,
                actual_frames: 0,
                output_path: seg_up_dir
                    .join(format!("seg_{:04}.mp4", sp.seg_index))
                    .to_string_lossy()
                    .into_owned(),
                blake3: None,
                duration_secs: 0.0,
                status: "pending".to_string(),
                updated_at: now.clone(),
            };
            db.upsert_segment(&rec)?;
        }
        segment_records = db.list_segments(&job.id)?;
    }

    let total_segments = segment_records.len().max(1);
    logger::log_info(format!(
        "Video pipeline ready job={} file='{}' {}x{}->{}x{} model={} codec={} rife={:?} segments={} safe_stage={}",
        job.id,
        job.input_path,
        job.src_width,
        job.src_height,
        job.target_width,
        job.target_height,
        job.model,
        job.codec,
        rife_mul,
        total_segments,
        use_safe_lossless_stage
    ));
    eta.set_segment(0, total_segments);
    eta.set_stage(PipelineStage::Upscale, 0.0);

    // 3. Process each segment (skipping BLAKE3-verified committed segments on resume!)
    let mut cumulative_frames_done: u64 = 0;
    let mut total_output_frames: u64 = 0;
    let mut completed_segments_count: usize = 0;
    let mut concat_paths: Vec<PathBuf> = Vec::with_capacity(segment_records.len());

    for seg in &segment_records {
        if control.is_cancelled() {
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(EngineError::Cancelled);
        }

        let seg_out = PathBuf::from(&seg.output_path);
        // Crash-recovery verification: skip committed segments whose BLAKE3 matches on disk
        if seg.status == "committed" && seg_out.is_file() {
            if let Some(ref expected_b3) = seg.blake3 {
                if let Ok(actual_b3) = blake3_file(&seg_out) {
                    if &actual_b3 == expected_b3 {
                        cumulative_frames_done += seg.expected_frames;
                        total_output_frames += seg.actual_frames;
                        completed_segments_count += 1;
                        concat_paths.push(seg_out);
                        eta.set_segment(completed_segments_count, total_segments);
                        eta.update_video_frame(cumulative_frames_done, None, Instant::now());
                        continue;
                    }
                }
            }
        }

        eta.set_segment(seg.seg_index + 1, total_segments);

        // Stage input for this segment
        let seg_in_path = if !use_safe_lossless_stage {
            fast_path_inputs
                .get(seg.seg_index)
                .cloned()
                .unwrap_or_else(|| seg_in_dir.join(format!("seg_{:04}.mp4", seg.seg_index)))
        } else {
            let staged = seg_in_dir.join(format!("seg_{:04}.mp4", seg.seg_index));
            let mut st_cmd = command_no_window(ffmpeg);
            st_cmd.args(["-hide_banner", "-v", "error", "-y", "-noautorotate"]);
            if seg.seg_index > 0 {
                let seek = (seg.start_pts - 0.002).max(0.0);
                st_cmd.args(["-ss", &format!("{seek:.6}")]);
            }
            st_cmd.arg("-i").arg(&input_path).args(["-map", "0:v:0"]);
            if let Some(vf) = ffmpeg_pre_denoise {
                st_cmd.args(["-vf", vf]);
            }
            st_cmd
                .args([
                    "-frames:v",
                    &seg.expected_frames.to_string(),
                    "-fps_mode",
                    "passthrough",
                    "-enc_time_base",
                    "-1",
                    "-c:v",
                    "libx264",
                    "-crf",
                    "0",
                    "-preset",
                    "ultrafast",
                    "-bf",
                    "0",
                    "-video_track_timescale",
                    "90000",
                ])
                .arg(&staged);

            let st_out = st_cmd.output()?;
            if !st_out.status.success() {
                return Err(EngineError::ProcessFailed(format!(
                    "Lossless B=0 staging failed for segment {}: {}",
                    seg.seg_index,
                    String::from_utf8_lossy(&st_out.stderr).trim()
                )));
            }
            staged
        };

        let seg_tmp_out = seg_up_dir.join(format!("seg_{:04}.tmp.mp4", seg.seg_index));
        let _ = std::fs::remove_file(&seg_tmp_out);

        #[cfg(target_os = "macos")]
        let seg_commit_src = match upscale_video_segment_macos(
            upscayl_bin,
            models_dir,
            ffmpeg,
            ffprobe,
            job,
            seg,
            &seg_in_path,
            &seg_tmp_out,
            &work_dir,
            use_safe_lossless_stage,
            ffmpeg_pre_denoise,
            rife_mul,
            cumulative_frames_done,
            &mut eta,
            &control,
            &on_progress,
        )
        .await
        {
            Ok(path) => path,
            Err(EngineError::Cancelled) => {
                let _ = std::fs::remove_dir_all(&work_dir);
                return Err(EngineError::Cancelled);
            }
            Err(e) => return Err(e),
        };

        #[cfg(not(target_os = "macos"))]
        let seg_commit_src = {
            // Run Video2X on this segment with raw-byte `\r`/`\n` progress streaming
            let mut cmd = tokio_command_with_priority(video2x, job.quiet_mode);
            cmd.arg("-i")
                .arg(&seg_in_path)
                .arg("-o")
                .arg(&seg_tmp_out)
                .args(video2x_processor_args(job))
                .args(["-d", &job.device_index.to_string()])
                .args(video2x_encoder_extra_args(&job.codec, job.quality_cq))
                .arg("--no-copy-streams")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = cmd.spawn()?;
            control.set_pid(child.id());

            let mut stdout = child
                .stdout
                .take()
                .ok_or_else(|| EngineError::ProcessFailed("Failed to capture Video2X stdout".into()))?;
            let stderr = child.stderr.take();

            let stderr_task = tokio::spawn(async move {
                let mut collected = String::new();
                if let Some(mut err) = stderr {
                    let _ = err.read_to_string(&mut collected).await;
                }
                collected
            });

            let mut parser = Video2xStreamParser::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stdout.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                let events = parser.push_bytes(&buf[..n]);
                for ev in events {
                    if let Video2xEvent::Progress(p) = ev {
                        let frame_now = cumulative_frames_done + p.current_frame.min(seg.expected_frames);
                        eta.update_video_frame(frame_now, p.fps, Instant::now());
                        emit_progress(&on_progress, &mut eta, &job.id, &control, false, None);
                    }
                }
            }
            let _ = parser.finish();

            let status = child.wait().await?;
            control.set_pid(None);
            let stderr_text = stderr_task.await.unwrap_or_default();

            if control.is_cancelled() {
                let _ = std::fs::remove_file(&seg_tmp_out);
                let _ = std::fs::remove_dir_all(&work_dir);
                return Err(EngineError::Cancelled);
            }

            if !is_video2x_exit_acceptable(status.code(), parser.saw_success_banner, &seg_tmp_out) {
                let _ = std::fs::remove_file(&seg_tmp_out);
                let errs = parser.error_lines.join(" | ");
                return Err(EngineError::ProcessFailed(format!(
                    "Video2X failed on segment {} (exit={:?}, banner={}): {} {}",
                    seg.seg_index,
                    status.code(),
                    parser.saw_success_banner,
                    errs,
                    stderr_text.trim()
                )));
            }

            // Optional RIFE post-upscale frame interpolation pass (e.g. 2x FPS via rife-v4.26)
            if let Some(mul) = rife_mul {
                let seg_rife_tmp = seg_up_dir.join(format!("seg_{:04}.rife.tmp.mp4", seg.seg_index));
                let _ = std::fs::remove_file(&seg_rife_tmp);

                emit_progress(
                    &on_progress,
                    &mut eta,
                    &job.id,
                    &control,
                    true,
                    Some(format!(
                        "Interpolating segment {} ({mul}x FPS, RIFE v4.26)",
                        seg.seg_index + 1
                    )),
                );

                let mut rife_cmd = tokio_command_with_priority(video2x, job.quiet_mode);
                rife_cmd
                    .arg("-i")
                    .arg(&seg_tmp_out)
                    .arg("-o")
                    .arg(&seg_rife_tmp)
                    .args([
                        "-p",
                        "rife",
                        "--rife-model",
                        "rife-v4.26",
                        "-m",
                        &mul.to_string(),
                        "-d",
                        &job.device_index.to_string(),
                    ])
                    .args(video2x_encoder_extra_args(&job.codec, job.quality_cq))
                    .arg("--no-copy-streams")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());

                let mut rife_child = rife_cmd.spawn()?;
                control.set_pid(rife_child.id());

                let mut rife_stdout = rife_child
                    .stdout
                    .take()
                    .ok_or_else(|| EngineError::ProcessFailed("Failed to capture RIFE stdout".into()))?;
                let rife_stderr = rife_child.stderr.take();
                let rife_stderr_task = tokio::spawn(async move {
                    let mut collected = String::new();
                    if let Some(mut err) = rife_stderr {
                        let _ = err.read_to_string(&mut collected).await;
                    }
                    collected
                });

                let mut rife_parser = Video2xStreamParser::new();
                let mut rbuf = [0u8; 4096];
                loop {
                    let n = rife_stdout.read(&mut rbuf).await?;
                    if n == 0 {
                        break;
                    }
                    let _ = rife_parser.push_bytes(&rbuf[..n]);
                }
                let _ = rife_parser.finish();

                let rife_status = rife_child.wait().await?;
                control.set_pid(None);
                let rife_stderr_text = rife_stderr_task.await.unwrap_or_default();

                let _ = std::fs::remove_file(&seg_tmp_out);

                if control.is_cancelled() {
                    let _ = std::fs::remove_file(&seg_rife_tmp);
                    let _ = std::fs::remove_dir_all(&work_dir);
                    return Err(EngineError::Cancelled);
                }

                if !is_video2x_exit_acceptable(
                    rife_status.code(),
                    rife_parser.saw_success_banner,
                    &seg_rife_tmp,
                ) {
                    let _ = std::fs::remove_file(&seg_rife_tmp);
                    return Err(EngineError::ProcessFailed(format!(
                        "Video2X RIFE failed on segment {} (exit={:?}, banner={}): {} {}",
                        seg.seg_index,
                        rife_status.code(),
                        rife_parser.saw_success_banner,
                        rife_parser.error_lines.join(" | "),
                        rife_stderr_text.trim()
                    )));
                }

                seg_rife_tmp
            } else {
                seg_tmp_out
            }
        };

        // fsync -> atomic rename -> verify frame count -> BLAKE3 -> commit SQLite row
        fsync_and_atomic_rename(&seg_commit_src, &seg_out)?;

        let (actual_frames, actual_dur) = probe_frame_count_and_duration(ffprobe, &seg_out)?;
        if let Err(e) = validate_segment_output(
            seg.seg_index,
            seg.expected_frames,
            seg.duration_secs,
            job.src_fps,
            actual_frames,
            actual_dur,
            rife_mul,
        ) {
            logger::log_error(format!("job={} {}", job.id, e));
            let _ = std::fs::remove_file(&seg_out);
            return Err(e);
        }

        let seg_b3 = blake3_file(&seg_out)?;
        logger::log_info(format!(
            "Segment committed job={} seg={}/{} frames={} (src={}) dur={:.3}s blake3={}",
            job.id,
            seg.seg_index + 1,
            total_segments,
            actual_frames,
            seg.expected_frames,
            actual_dur,
            &seg_b3[..12.min(seg_b3.len())]
        ));
        let committed = JobSegmentRecord {
            job_id: job.id.clone(),
            seg_index: seg.seg_index,
            start_pts: seg.start_pts,
            end_pts: seg.end_pts,
            expected_frames: seg.expected_frames,
            actual_frames,
            output_path: seg_out.to_string_lossy().into_owned(),
            blake3: Some(seg_b3),
            duration_secs: actual_dur,
            status: "committed".to_string(),
            updated_at: Utc::now().to_rfc3339(),
        };
        db.upsert_segment(&committed)?;

        // Delete staged lossless B=0 input immediately to keep scratch disk minimal
        if use_safe_lossless_stage {
            let _ = std::fs::remove_file(&seg_in_path);
        }

        cumulative_frames_done += seg.expected_frames;
        total_output_frames += actual_frames;
        completed_segments_count += 1;
        concat_paths.push(seg_out);

        eta.update_video_frame(cumulative_frames_done, None, Instant::now());
        db.update_job_progress(
            &job.id,
            eta.overall_progress_pct(),
            "upscale",
            completed_segments_count,
            total_segments,
            eta.active_elapsed_secs(),
        )?;
        emit_progress(&on_progress, &mut eta, &job.id, &control, true, None);

        // Honor "pause after current segment" (VRAM is now completely free!)
        if control.should_pause_after_segment() && completed_segments_count < total_segments {
            return Err(EngineError::PausedAfterSegment);
        }

        // Quiet / Thermal Mode inter-segment cooldown and temperature guard
        if job.quiet_mode && completed_segments_count < total_segments {
            // Brief 1.5s thermal breathing room between segments
            for _ in 0..3 {
                if control.is_cancelled() {
                    let _ = std::fs::remove_dir_all(&work_dir);
                    return Err(EngineError::Cancelled);
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }

            if let Some(ref read_temp) = temp_provider {
                let max_temp = job.max_temp_c.unwrap_or(80);
                if let Some(cur_temp) = read_temp() {
                    if cur_temp >= max_temp {
                        let resume_temp = max_temp.saturating_sub(5);
                        eta.set_stage(
                            PipelineStage::Cooling,
                            (cumulative_frames_done as f64 / job.src_frames.max(1) as f64)
                                .clamp(0.0, 1.0),
                        );
                        let _ = db.update_job_progress(
                            &job.id,
                            eta.overall_progress_pct(),
                            "cooling",
                            completed_segments_count,
                            total_segments,
                            eta.active_elapsed_secs(),
                        );
                        emit_progress(
                            &on_progress,
                            &mut eta,
                            &job.id,
                            &control,
                            true,
                            Some(format!(
                                "GPU at {cur_temp}°C (limit {max_temp}°C) — cooling to {resume_temp}°C"
                            )),
                        );

                        let cool_start = Instant::now();
                        while cool_start.elapsed() < std::time::Duration::from_secs(120) {
                            if control.is_cancelled() {
                                let _ = std::fs::remove_dir_all(&work_dir);
                                return Err(EngineError::Cancelled);
                            }
                            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                            match read_temp() {
                                Some(t) if t <= resume_temp => break,
                                Some(t) => {
                                    emit_progress(
                                        &on_progress,
                                        &mut eta,
                                        &job.id,
                                        &control,
                                        true,
                                        Some(format!(
                                            "GPU cooling: {t}°C → {resume_temp}°C"
                                        )),
                                    );
                                }
                                None => break,
                            }
                        }
                        eta.set_stage(
                            PipelineStage::Upscale,
                            (cumulative_frames_done as f64 / job.src_frames.max(1) as f64)
                                .clamp(0.0, 1.0),
                        );
                    }
                }
            }
        }
    }

    // 4. Finalization: concat -> optional VFR PTS restamp -> optional Lanczos downscale -> mux audio/subs + rotation
    eta.set_stage(PipelineStage::Finalize, 0.1);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Concatenating segments and muxing original audio/subtitles".to_string()),
    );

    let concat_list_path = work_dir.join("concat.txt");
    let concat_body: String = concat_paths
        .iter()
        .map(|p| {
            let escaped = p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
            format!("file '{escaped}'\n")
        })
        .collect();
    std::fs::write(&concat_list_path, concat_body)?;

    let concat_video_mp4 = work_dir.join("concat_video.mp4");
    let concat_out = command_no_window(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(&concat_list_path)
        .args(["-c", "copy", "-video_track_timescale", "90000"])
        .arg(&concat_video_mp4)
        .output()?;

    if !concat_out.status.success() {
        return Err(EngineError::ProcessFailed(format!(
            "FFmpeg concat failed: {}",
            String::from_utf8_lossy(&concat_out.stderr).trim()
        )));
    }

    // 4a. Lossless VFR PTS/DTS re-stamping (zero video re-encoding; skipped when RIFE changes frame count)
    let mut ready_video = concat_video_mp4.clone();
    if job.src_is_vfr && rife_mul.is_none() {
        if let Some(ref pts_table) = pts_90k {
            eta.set_stage(PipelineStage::Finalize, 0.3);
            emit_progress(
                &on_progress,
                &mut eta,
                &job.id,
                &control,
                true,
                Some("Restoring exact VFR packet timestamps".to_string()),
            );
            let restamped = work_dir.join("concat_vfr_restamped.mp4");
            restamp_mp4_vfr(&ready_video, &restamped, pts_table)?;
            ready_video = restamped;
        }
    }

    // 4b. Optional Lanczos downscale to exact target coded dimensions
    // (On macOS, downscaling already happens directly from lossless PNGs during segment encode.)
    #[cfg(not(target_os = "macos"))]
    if job.needs_downscale {
        eta.set_stage(PipelineStage::Finalize, 0.5);
        emit_progress(
            &on_progress,
            &mut eta,
            &job.id,
            &control,
            true,
            Some(format!(
                "Scaling to {}x{} (Lanczos)",
                job.target_width, job.target_height
            )),
        );
        let scaled_mp4 = work_dir.join("scaled_video.mp4");
        let scale_filter = format!(
            "scale={}:{}:flags=lanczos",
            job.target_width, job.target_height
        );
        let mut sc_cmd = command_no_window(ffmpeg);
        sc_cmd
            .args(["-hide_banner", "-v", "error", "-y", "-noautorotate", "-i"])
            .arg(&ready_video)
            .args([
                "-vf",
                &scale_filter,
                "-fps_mode",
                "passthrough",
                "-enc_time_base",
                "-1",
            ])
            .args(encoder_args_for_ffmpeg(&job.codec, job.quality_cq))
            .args(["-video_track_timescale", "90000"])
            .arg(&scaled_mp4);

        let sc_out = sc_cmd.output()?;
        if !sc_out.status.success() {
            return Err(EngineError::ProcessFailed(format!(
                "FFmpeg Lanczos downscale failed: {}",
                String::from_utf8_lossy(&sc_out.stderr).trim()
            )));
        }
        ready_video = scaled_mp4;
    }

    // 4c. Final mux with original audio + subtitle streams + rotation metadata into `.part`
    eta.set_stage(PipelineStage::Finalize, 0.7);
    if let Some(parent) = part_output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(&part_output_path);

    let ext = final_output_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();

    let mut mux_cmd = command_no_window(ffmpeg);
    mux_cmd.args(["-hide_banner", "-v", "error", "-y"]);
    if job.src_rotation != 0 {
        mux_cmd.args(["-display_rotation:v:0", &job.src_rotation.to_string()]);
    }
    mux_cmd
        .arg("-i")
        .arg(&ready_video)
        .arg("-i")
        .arg(&input_path)
        .args(["-map", "0:v:0"]);

    if job.src_audio_streams > 0 {
        mux_cmd.args(["-map", "1:a"]);
    }
    if job.src_subtitle_streams > 0 {
        mux_cmd.args(["-map", "1:s"]);
    }
    mux_cmd.args(["-c", "copy"]);
    if ext == "mp4" || ext == "mov" || ext == "m4v" {
        mux_cmd.args(["-video_track_timescale", "90000", "-movflags", "+faststart"]);
    }
    mux_cmd.arg(&part_output_path);

    let mux_out = mux_cmd.output()?;
    if !mux_out.status.success() {
        let _ = std::fs::remove_file(&part_output_path);
        return Err(EngineError::ProcessFailed(format!(
            "Final mux failed: {}",
            String::from_utf8_lossy(&mux_out.stderr).trim()
        )));
    }

    // 5. Mandatory 4-Check Final Gate BEFORE renaming `.part` -> final path!
    eta.set_stage(PipelineStage::Finalize, 0.85);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Running 4-Check Final Integrity Gate".to_string()),
    );

    let expected_gate_frames = if rife_mul.is_some() {
        total_output_frames
    } else {
        job.src_frames
    };
    let effective_fps = job.src_fps * rife_mul.unwrap_or(1) as f64;
    let rife_dur_tol = rife_mul.map(|_| {
        ((total_segments as f64 / job.src_fps.max(1.0)) + 0.15).max(0.25)
    });

    let gate = match run_four_check_gate_with_tolerance(
        tools,
        expected_gate_frames,
        job.src_duration_secs,
        effective_fps,
        &src_audio_hash,
        &src_sub_hash,
        job.src_audio_streams,
        job.src_subtitle_streams,
        &part_output_path,
        rife_dur_tol,
    ) {
        Ok(report) => {
            logger::log_info(format!(
                "4-Check Final Gate PASSED job={} frames={}/{} dur={:.3}s/{:.3}s",
                job.id,
                report.dst_frames,
                report.src_frames,
                report.dst_duration_secs,
                report.src_duration_secs
            ));
            report
        }
        Err(e) => {
            logger::log_error(format!("job={} {}", job.id, e));
            let _ = std::fs::remove_file(&part_output_path);
            return Err(e);
        }
    };

    // 6. Atomic commit `.part` -> final path + final BLAKE3 hash + update speed_stats
    fsync_and_atomic_rename(&part_output_path, &final_output_path)?;
    let output_blake3 = blake3_file(&final_output_path)?;
    let output_file_size = std::fs::metadata(&final_output_path)?.len();

    if let Some(measured_ms_mp) = eta.measured_ms_per_megapixel(job.src_width, job.src_height) {
        let _ = db.record_speed_stat(&job.model, job.scale_factor, &job.gpu_name, measured_ms_mp);
    }

    // Cleanup scratch work directory only after full commit
    let _ = std::fs::remove_dir_all(&work_dir);

    let elapsed_secs = eta.active_elapsed_secs();
    eta.set_stage(PipelineStage::Completed, 1.0);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Completed and verified".to_string()),
    );

    Ok(PipelineCompletion {
        output_path: final_output_path,
        output_blake3,
        output_file_size,
        elapsed_secs,
        final_gate: Some(gate),
    })
}

async fn run_photo_pipeline(
    db: &Database,
    tools: &ToolPaths,
    job: &JobRecord,
    control: Arc<JobControl>,
    on_progress: ProgressCallback,
) -> EngineResult<PipelineCompletion> {
    let upscayl_bin = tools
        .upscayl_bin
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(
                if cfg!(windows) { "upscayl-bin.exe" } else { "upscayl-bin" }.to_string(),
            )
        })?;
    let models_dir = tools
        .models_dir
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("models directory".to_string()))?;
    let ffmpeg = tools
        .ffmpeg
        .as_ref()
        .ok_or_else(|| {
            EngineError::ToolNotFound(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }.to_string())
        })?;

    let input_path = PathBuf::from(&job.input_path);
    let final_output_path = PathBuf::from(&job.output_path);
    let part_output_path = part_path_for(&final_output_path);

    let ms_per_mp = db
        .get_speed_stat(&job.model, job.scale_factor, &job.gpu_name)?
        .map(|s| s.ms_per_megapixel)
        .unwrap_or_else(|| fallback_ms_per_megapixel(MediaType::Image, &job.model, job.scale_factor));

    let mut eta = EtaEstimator::new(
        MediaType::Image,
        job.src_width,
        job.src_height,
        1,
        1,
        ms_per_mp,
    );
    eta.set_stage(PipelineStage::Probe, 0.5);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Fingerprinting source image".to_string()),
    );

    let fp = compute_source_fingerprint(&input_path)?;
    let work_dir = job
        .work_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_work_root().join(&job.id));
    std::fs::create_dir_all(&work_dir)?;

    db.update_job_source_metadata(
        &job.id,
        &fp.blake3,
        fp.file_size,
        fp.mtime_ns_compat(),
        "",
        "",
        &work_dir.to_string_lossy(),
        1,
    )?;

    if control.is_cancelled() {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(EngineError::Cancelled);
    }

    let raw_up_path = work_dir.join("upscaled_raw.png");
    let _ = std::fs::remove_file(&raw_up_path);

    eta.set_stage(PipelineStage::Upscale, 0.0);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Upscaling photo with AI model".to_string()),
    );

    let effective_input_path = if let Some(vf) = ffmpeg_denoise_filter(job.denoise_level.as_deref())
    {
        let prefiltered = work_dir.join("prefiltered.png");
        let pf_out = command_no_window(ffmpeg)
            .args(["-hide_banner", "-v", "error", "-y", "-i"])
            .arg(&input_path)
            .args(["-vf", vf, "-frames:v", "1"])
            .arg(&prefiltered)
            .output()?;
        if !pf_out.status.success() || !prefiltered.is_file() {
            let _ = std::fs::remove_dir_all(&work_dir);
            return Err(EngineError::ProcessFailed(format!(
                "Photo denoise pre-filter failed: {}",
                String::from_utf8_lossy(&pf_out.stderr).trim()
            )));
        }
        prefiltered
    } else {
        input_path.clone()
    };

    let effective_models_dir = resolve_ncnn_models_dir(models_dir, &job.model);

    let mut cmd = tokio_command_with_priority(upscayl_bin, job.quiet_mode);
    cmd.arg("-i")
        .arg(&effective_input_path)
        .arg("-o")
        .arg(&raw_up_path)
        .arg("-m")
        .arg(&effective_models_dir)
        .args([
            "-n",
            &job.model,
            "-z",
            &job.model_native_scale.to_string(),
            "-s",
            &job.scale_factor.to_string(),
            "-g",
            &job.device_index.to_string(),
            "-f",
            "png",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    control.set_pid(child.id());

    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| EngineError::ProcessFailed("Failed to capture upscayl-bin stderr".into()))?;
    let mut reader = BufReader::new(stderr).lines();
    let mut saw_banner = false;
    let mut err_lines = Vec::new();

    while let Some(line) = reader.next_line().await? {
        match parse_upscayl_line(&line) {
            Some(UpscaylEvent::Progress(pct)) => {
                eta.update_photo_percent(pct, Instant::now());
                emit_progress(&on_progress, &mut eta, &job.id, &control, false, None);
            }
            Some(UpscaylEvent::SuccessBanner) => {
                saw_banner = true;
                eta.update_photo_percent(100.0, Instant::now());
                emit_progress(&on_progress, &mut eta, &job.id, &control, true, None);
            }
            None => {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('[') {
                    err_lines.push(trimmed.to_string());
                }
            }
        }
    }

    let status = child.wait().await?;
    control.set_pid(None);

    if control.is_cancelled() {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(EngineError::Cancelled);
    }

    if !status.success() || !raw_up_path.is_file() {
        let _ = std::fs::remove_dir_all(&work_dir);
        return Err(EngineError::ProcessFailed(format!(
            "upscayl-bin failed (exit={:?}, banner={}): {}",
            status.code(),
            saw_banner,
            err_lines.join(" | ")
        )));
    }

    // Finalize: optional Lanczos resize to exact target dims + format conversion -> `.part`
    eta.set_stage(PipelineStage::Finalize, 0.3);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Finalizing output image and computing BLAKE3 hash".to_string()),
    );

    if let Some(parent) = part_output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(&part_output_path);

    let out_ext = final_output_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    if job.needs_downscale || out_ext != "png" {
        let scale_filter = format!(
            "scale={}:{}:flags=lanczos",
            job.target_width, job.target_height
        );
        let mut ff = command_no_window(ffmpeg);
        ff.args(["-hide_banner", "-v", "error", "-y", "-i"])
            .arg(&raw_up_path)
            .args(["-vf", &scale_filter, "-frames:v", "1"]);
        if out_ext == "jpg" || out_ext == "jpeg" {
            ff.args(["-q:v", "2"]);
        } else if out_ext == "webp" {
            ff.args(["-quality", "95"]);
        }
        ff.arg(&part_output_path);

        let out = ff.output()?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&part_output_path);
            return Err(EngineError::ProcessFailed(format!(
                "FFmpeg photo finalize failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
    } else {
        std::fs::copy(&raw_up_path, &part_output_path)?;
    }

    // Atomic rename `.part` -> final output + BLAKE3 hash
    fsync_and_atomic_rename(&part_output_path, &final_output_path)?;
    let output_blake3 = blake3_file(&final_output_path)?;
    let output_file_size = std::fs::metadata(&final_output_path)?.len();

    if let Some(measured_ms_mp) = eta.measured_ms_per_megapixel(job.src_width, job.src_height) {
        let _ = db.record_speed_stat(&job.model, job.scale_factor, &job.gpu_name, measured_ms_mp);
    }

    let _ = std::fs::remove_dir_all(&work_dir);

    let elapsed_secs = eta.active_elapsed_secs();
    eta.set_stage(PipelineStage::Completed, 1.0);
    emit_progress(
        &on_progress,
        &mut eta,
        &job.id,
        &control,
        true,
        Some("Completed and verified".to_string()),
    );

    Ok(PipelineCompletion {
        output_path: final_output_path,
        output_blake3,
        output_file_size,
        elapsed_secs,
        final_gate: None,
    })
}

trait FingerprintCompat {
    fn mtime_ns_compat(&self) -> i64;
}

impl FingerprintCompat for SourceFingerprint {
    fn mtime_ns_compat(&self) -> i64 {
        self.mtime_utc_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_denoise_levels_and_ffmpeg_filters_cleanly() {
        assert_eq!(denoise_level_index(None), 0);
        assert_eq!(denoise_level_index(Some("off")), 0);
        assert_eq!(denoise_level_index(Some("light")), 1);
        assert_eq!(denoise_level_index(Some("low")), 1);
        assert_eq!(denoise_level_index(Some("medium")), 2);
        assert_eq!(denoise_level_index(Some("strong")), 3);
        assert_eq!(denoise_level_index(Some("high")), 3);

        assert!(ffmpeg_denoise_filter(None).is_none());
        assert!(ffmpeg_denoise_filter(Some("off")).is_none());
        assert!(ffmpeg_denoise_filter(Some("light"))
            .unwrap()
            .contains("deblock=filter=weak:block=4,hqdn3d="));
        assert!(ffmpeg_denoise_filter(Some("strong"))
            .unwrap()
            .contains("deblock=filter=strong:block=4,hqdn3d="));
    }

    #[test]
    fn computes_expected_rife_frame_ranges() {
        assert_eq!(expected_rife_frame_range(100, 1), (100, 100));
        let (min2, max2) = expected_rife_frame_range(480, 2);
        assert!(min2 <= 955 && max2 >= 960);
        let (min4, max4) = expected_rife_frame_range(100, 4);
        assert!(min4 <= 397 && max4 >= 400);
    }

    #[test]
    fn validates_rife_and_exact_segment_outputs() {
        // Non-RIFE requires exact frame match
        assert!(validate_segment_output(0, 480, 15.9, 30.0, 480, 15.9, None).is_ok());
        assert!(validate_segment_output(0, 480, 15.9, 30.0, 479, 15.86, None).is_err());

        // Regression test for real-world 720p->2K 30.2fps phone video with RIFE 2x:
        // seg_0000 had 480 src frames (15.897s) -> RIFE output 955 frames at 60fps
        assert!(
            validate_segment_output(0, 480, 15.896867, 30.2069, 955, 15.89, Some(2)).is_ok()
        );

        // VFR clip with RIFE 2x where duration matches even with wider FPS drift
        assert!(
            validate_segment_output(0, 400, 15.0, 26.7, 720, 15.02, Some(2)).is_ok()
        );

        // Truncated/corrupted RIFE output must still be rejected
        assert!(
            validate_segment_output(0, 480, 15.897, 30.2, 420, 7.0, Some(2)).is_err()
        );
    }

    #[test]
    fn maps_video_models_to_bsd3_ncnn_weights_for_macos_pipeline() {
        assert_eq!(
            map_video_model_to_ncnn("realesrgan-plus", 4),
            ("realesrgan-x4plus".to_string(), 4, 4)
        );
        assert_eq!(
            map_video_model_to_ncnn("realesrgan-plus-anime", 4),
            ("realesrgan-x4plus-anime".to_string(), 4, 4)
        );
        assert_eq!(
            map_video_model_to_ncnn("realesr-animevideov3", 2),
            ("realesr-animevideov3-x2".to_string(), 2, 2)
        );
        assert_eq!(
            map_video_model_to_ncnn("realesr-animevideov3", 3),
            ("realesr-animevideov3-x3".to_string(), 3, 3)
        );
        assert_eq!(
            map_video_model_to_ncnn("realcugan-se", 2),
            ("realesr-animevideov3-x2".to_string(), 2, 2)
        );
        assert_eq!(
            map_video_model_to_ncnn("4x-ultrasharp", 4),
            ("4x-ultrasharp".to_string(), 4, 4)
        );
    }

    #[test]
    fn maps_cq_to_videotoolbox_qv_and_builds_hevc_args() {
        assert!(videotoolbox_qv_from_cq(14) > videotoolbox_qv_from_cq(20));
        assert!(videotoolbox_qv_from_cq(20) > videotoolbox_qv_from_cq(30));
        assert_eq!(videotoolbox_qv_from_cq(20), 65);

        let args = encoder_args_for_ffmpeg("hevc_videotoolbox", 20);
        assert_eq!(
            args,
            vec!["-c:v", "hevc_videotoolbox", "-q:v", "65", "-tag:v", "hvc1"]
        );
        let h264_args = encoder_args_for_ffmpeg("h264_videotoolbox", 20);
        assert_eq!(h264_args, vec!["-c:v", "h264_videotoolbox", "-q:v", "65"]);
    }
}
