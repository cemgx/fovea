use crate::db::{ensure_job_exists, Database, JobRecord};
use crate::engine::discovery::probe_engine_status;
use crate::engine::eta::{EtaState, JobProgressEvent};
use crate::engine::integrity::blake3_file;
use crate::engine::logger;
use crate::engine::output::{check_disk_space, part_path_for, resolve_output_path};
use crate::engine::pipeline::{
    run_job_pipeline_with_thermal, JobControl, ProgressCallback, TempProvider,
};
use crate::engine::planner::plan_upscale;
use crate::engine::probe::probe_media;
use crate::engine::process::{resume_process, suspend_process, terminate_process, SleepGuard};
use crate::engine::{
    EngineError, EngineResult, JobStatus, OutputMode, PauseMode, PipelineStage, TargetPreset,
};
use crate::hardware::monitor::HardwareMonitor;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnqueueRequest {
    pub input_path: String,
    pub target_preset: String,
    pub model: Option<String>,
    pub output_mode: Option<OutputMode>,
    pub device_index: Option<u32>,
    pub codec: Option<String>,
    pub quality_cq: Option<u32>,
    #[serde(default)]
    pub interpolate_fps: Option<u32>,
    #[serde(default)]
    pub denoise_level: Option<String>,
    #[serde(default)]
    pub quiet_mode: Option<bool>,
    #[serde(default)]
    pub max_temp_c: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityVerificationResult {
    pub job_id: String,
    pub output_path: String,
    pub file_exists: bool,
    pub expected_blake3: Option<String>,
    pub actual_blake3: Option<String>,
    pub matches: bool,
}

struct ActiveJobState {
    job_id: String,
    control: Arc<JobControl>,
    sleep_guard: Option<SleepGuard>,
}

#[derive(Clone)]
pub struct QueueManager {
    db: Database,
    active: Arc<Mutex<Option<ActiveJobState>>>,
    wake: Arc<Notify>,
    on_progress: ProgressCallback,
    hardware: Option<HardwareMonitor>,
}

impl QueueManager {
    pub fn new(db: Database, on_progress: ProgressCallback) -> Self {
        Self::create(db, None, on_progress)
    }

    pub fn with_hardware(
        db: Database,
        hardware: HardwareMonitor,
        on_progress: ProgressCallback,
    ) -> Self {
        Self::create(db, Some(hardware), on_progress)
    }

    fn create(
        db: Database,
        hardware: Option<HardwareMonitor>,
        on_progress: ProgressCallback,
    ) -> Self {
        let _ = db.recover_interrupted_jobs();
        let manager = Self {
            db,
            active: Arc::new(Mutex::new(None)),
            wake: Arc::new(Notify::new()),
            on_progress,
            hardware,
        };
        manager.spawn_worker_loop();
        manager
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    fn spawn_worker_loop(&self) {
        let mgr = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let next_job = match mgr.db.next_queued_job() {
                    Ok(Some(j)) => j,
                    Ok(None) => {
                        mgr.wake.notified().await;
                        continue;
                    }
                    Err(_) => {
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        continue;
                    }
                };

                mgr.execute_single_job(next_job).await;
            }
        });
    }

    async fn execute_single_job(&self, job: JobRecord) {
        let settings = self.db.get_settings().unwrap_or_default();
        let status = match probe_engine_status() {
            Ok(s) => s,
            Err(e) => {
                let _ = self.db.update_job_status(
                    &job.id,
                    JobStatus::Failed,
                    "failed",
                    Some(&e.to_string()),
                );
                return;
            }
        };

        let control = Arc::new(JobControl::new());
        let sleep_guard = if settings.prevent_sleep {
            Some(SleepGuard::acquire())
        } else {
            None
        };

        {
            let mut active = self.active.lock().unwrap();
            *active = Some(ActiveJobState {
                job_id: job.id.clone(),
                control: control.clone(),
                sleep_guard,
            });
        }

        let _ = self
            .db
            .update_job_status(&job.id, JobStatus::Running, "probe", None);
        logger::log_info(format!(
            "Job started id={} media={} input='{}' target={} model={} rife={:?}",
            job.id,
            job.media_type.as_str(),
            job.input_path,
            job.target_preset,
            job.model,
            job.interpolate_fps
        ));

        let temp_provider: Option<TempProvider> = self.hardware.as_ref().map(|hw| {
            let hw_clone = hw.clone();
            Arc::new(move || hw_clone.get_latest().temp_c) as TempProvider
        });

        let result = run_job_pipeline_with_thermal(
            &self.db,
            &status.tools,
            &job,
            settings.segment_duration_secs.max(4),
            control.clone(),
            self.on_progress.clone(),
            temp_provider,
        )
        .await;

        // Release active state & SleepGuard
        {
            let mut active = self.active.lock().unwrap();
            *active = None;
        }

        match result {
            Ok(done) => {
                logger::log_info(format!(
                    "Job completed id={} output='{}' size={} elapsed={:.1}s blake3={}",
                    job.id,
                    done.output_path.display(),
                    done.output_file_size,
                    done.elapsed_secs,
                    &done.output_blake3[..12.min(done.output_blake3.len())]
                ));
                let _ = self.db.mark_job_completed(
                    &job.id,
                    &done.output_blake3,
                    done.output_file_size,
                    done.elapsed_secs,
                );
            }
            Err(EngineError::Cancelled) => {
                logger::log_warn(format!("Job cancelled id={}", job.id));
                let _ = self
                    .db
                    .update_job_status(&job.id, JobStatus::Cancelled, "cancelled", None);
                self.emit_terminal_event(&job, PipelineStage::Cancelled, None);
            }
            Err(EngineError::PausedAfterSegment) => {
                logger::log_info(format!("Job paused after segment id={}", job.id));
                let _ = self
                    .db
                    .update_job_status(&job.id, JobStatus::Paused, "paused", None);
                self.emit_terminal_event(
                    &job,
                    PipelineStage::Paused,
                    Some("Paused after segment (VRAM freed)".to_string()),
                );
            }
            Err(e) => {
                let msg = e.to_string();
                logger::log_error(format!("Job FAILED id={} error={}", job.id, msg));
                let _ = self
                    .db
                    .update_job_status(&job.id, JobStatus::Failed, "failed", Some(&msg));
                self.emit_terminal_event(&job, PipelineStage::Failed, Some(msg));
            }
        }
    }

    fn emit_terminal_event(&self, job: &JobRecord, stage: PipelineStage, message: Option<String>) {
        let fresh = self.db.get_job(&job.id).ok().flatten();
        let progress_pct = fresh.as_ref().map(|j| j.progress).unwrap_or(job.progress);
        let completed_segments = fresh
            .as_ref()
            .map(|j| j.completed_segments)
            .unwrap_or(job.completed_segments);
        let total_segments = fresh
            .as_ref()
            .map(|j| j.total_segments)
            .unwrap_or(job.total_segments);
        let elapsed_secs = fresh
            .as_ref()
            .map(|j| j.elapsed_secs)
            .unwrap_or(job.elapsed_secs);

        (self.on_progress)(JobProgressEvent {
            job_id: job.id.clone(),
            stage,
            progress_pct,
            current_frame: 0,
            total_frames: job.src_frames,
            current_segment: completed_segments,
            total_segments: total_segments.max(1),
            fps: None,
            eta_state: match stage {
                PipelineStage::Paused => EtaState::Paused,
                PipelineStage::Completed => EtaState::Completed,
                _ => EtaState::Calculating,
            },
            eta_secs: None,
            estimated_finish_utc: None,
            elapsed_secs,
            active_pid: None,
            message,
        });
    }

    pub fn enqueue_job(&self, req: EnqueueRequest) -> EngineResult<JobRecord> {
        let settings = self.db.get_settings()?;
        let engine_status = probe_engine_status()?;
        let input_path = PathBuf::from(&req.input_path);

        let probe = probe_media(
            &engine_status.tools,
            &input_path,
            None,
            settings.segment_duration_secs.max(4) as f64,
        )?;

        let preset = TargetPreset::from_label(&req.target_preset)?;
        let model = req.model.unwrap_or_else(|| match probe.media_type {
            crate::engine::MediaType::Video => settings.default_video_model.clone(),
            crate::engine::MediaType::Image => settings.default_photo_model.clone(),
        });

        let plan = plan_upscale(&probe, preset, &model)?;
        let output_mode = req.output_mode.unwrap_or(settings.output_mode.clone());
        let output_path = resolve_output_path(&input_path, plan.target_label.as_str(), &output_mode, None)?;

        // Check disk space before enqueueing
        let disk = check_disk_space(
            output_path.parent().unwrap_or(&output_path),
            plan.estimated_output_bytes + plan.estimated_scratch_bytes,
        )?;
        if !disk.is_sufficient {
            return Err(EngineError::InsufficientDiskSpace(
                disk.warning
                    .unwrap_or_else(|| "Not enough disk space for output".to_string()),
            ));
        }

        let device_index = req
            .device_index
            .or(settings.selected_device_index)
            .unwrap_or(engine_status.default_device_index);
        let gpu_name = engine_status
            .devices
            .iter()
            .find(|d| d.index == device_index)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Unknown GPU".to_string());

        let codec = match req.codec.as_deref() {
            Some(c) if !c.is_empty() && c != "auto" => c.to_string(),
            _ if settings.codec_preference != "auto" && !settings.codec_preference.is_empty() => {
                settings.codec_preference.clone()
            }
            _ => engine_status.preferred_encoder.clone(),
        };

        let now = Utc::now().to_rfc3339();
        let job_id = Uuid::new_v4().to_string();
        let queue_order = self.db.next_queue_order()?;
        let pts_json = probe
            .pts_90k
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;

        let job = JobRecord {
            id: job_id,
            status: JobStatus::Queued,
            media_type: probe.media_type,
            input_path: probe.path,
            output_path: output_path.to_string_lossy().into_owned(),
            target_preset: plan.target_label,
            target_width: plan.target_coded_width,
            target_height: plan.target_coded_height,
            model: plan.model,
            processor: plan.processor,
            scale_factor: plan.engine_scale,
            model_native_scale: plan.model_native_scale,
            needs_downscale: plan.needs_lanczos_downscale,
            device_index,
            gpu_name,
            codec,
            quality_cq: req.quality_cq.unwrap_or(settings.quality_cq),
            src_width: probe.coded_width,
            src_height: probe.coded_height,
            src_frames: probe.nb_frames.max(1),
            src_duration_secs: probe.duration_secs,
            src_fps: if probe.avg_frame_rate > 0.0 {
                probe.avg_frame_rate
            } else {
                30.0
            },
            src_rotation: probe.rotation,
            src_audio_streams: probe.audio_streams,
            src_subtitle_streams: probe.subtitle_streams,
            src_is_vfr: probe.is_vfr,
            src_has_b_frames: probe.has_b_frames,
            src_is_open_gop: probe.is_open_gop,
            src_blake3: None,
            src_file_size: probe.file_size,
            src_mtime_ns: 0,
            src_audio_hash: None,
            src_sub_hash: None,
            src_pts_json: pts_json,
            total_segments: probe.segment_splits.len().max(1),
            completed_segments: 0,
            progress: 0.0,
            stage: "queued".to_string(),
            work_dir: None,
            output_blake3: None,
            output_file_size: None,
            error_message: None,
            queue_order,
            created_at: now.clone(),
            updated_at: now,
            completed_at: None,
            elapsed_secs: 0.0,
            thumbnail_path: probe.thumbnail_path,
            interpolate_fps: match (probe.media_type, req.interpolate_fps) {
                (crate::engine::MediaType::Video, Some(mul)) if mul >= 2 => Some(mul),
                _ => None,
            },
            denoise_level: req
                .denoise_level
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty() && s != "off"),
            quiet_mode: req.quiet_mode.unwrap_or(settings.quiet_mode),
            max_temp_c: req.max_temp_c.or(settings.max_temp_c),
        };

        self.db.insert_job(&job)?;
        logger::log_info(format!(
            "Job enqueued id={} input='{}' target={} model={} segments={}",
            job.id, job.input_path, job.target_preset, job.model, job.total_segments
        ));
        self.wake.notify_one();
        Ok(job)
    }

    pub fn pause_job(&self, job_id: &str, mode: PauseMode) -> EngineResult<JobRecord> {
        let job = ensure_job_exists(&self.db, job_id)?;

        let mut active_guard = self.active.lock().unwrap();
        if let Some(active) = active_guard.as_mut() {
            if active.job_id == job_id {
                match mode {
                    PauseMode::Instant => {
                        if let Some(pid) = active.control.get_pid() {
                            suspend_process(pid)?;
                            active.control.suspended.store(true, Ordering::SeqCst);
                        }
                        // Drop sleep guard while paused so OS can sleep if user leaves it paused
                        active.sleep_guard = None;
                        self.db
                            .update_job_status(job_id, JobStatus::Paused, "paused", None)?;
                        drop(active_guard);
                        self.emit_terminal_event(
                            &job,
                            PipelineStage::Paused,
                            Some("Paused immediately".to_string()),
                        );
                        return ensure_job_exists(&self.db, job_id);
                    }
                    PauseMode::AfterSegment => {
                        active
                            .control
                            .pause_after_segment
                            .store(true, Ordering::SeqCst);
                        return Ok(job);
                    }
                }
            }
        }
        drop(active_guard);

        // If job is queued (not yet running), mark paused directly
        if job.status == JobStatus::Queued {
            self.db
                .update_job_status(job_id, JobStatus::Paused, "paused", None)?;
        }
        ensure_job_exists(&self.db, job_id)
    }

    pub fn resume_job(&self, job_id: &str) -> EngineResult<JobRecord> {
        let job = ensure_job_exists(&self.db, job_id)?;

        // Case 1: Job is currently suspended in memory via NtSuspendProcess
        {
            let mut active_guard = self.active.lock().unwrap();
            if let Some(active) = active_guard.as_mut() {
                if active.job_id == job_id {
                    active
                        .control
                        .pause_after_segment
                        .store(false, Ordering::SeqCst);
                    if active.control.suspended.swap(false, Ordering::SeqCst) {
                        if let Some(pid) = active.control.get_pid() {
                            resume_process(pid)?;
                        }
                        let prevent_sleep =
                            self.db.get_settings().map(|s| s.prevent_sleep).unwrap_or(true);
                        if prevent_sleep && active.sleep_guard.is_none() {
                            active.sleep_guard = Some(SleepGuard::acquire());
                        }
                        self.db
                            .update_job_status(job_id, JobStatus::Running, "upscale", None)?;
                    }
                    drop(active_guard);
                    return ensure_job_exists(&self.db, job_id);
                }
            }
        }

        // Case 2: Job was paused after segment, paused while queued, or interrupted by crash
        if matches!(job.status, JobStatus::Paused | JobStatus::Failed) {
            self.db
                .update_job_status(job_id, JobStatus::Queued, "queued", None)?;
            self.wake.notify_one();
        }
        ensure_job_exists(&self.db, job_id)
    }

    pub fn cancel_job(&self, job_id: &str) -> EngineResult<JobRecord> {
        let job = ensure_job_exists(&self.db, job_id)?;

        {
            let active_guard = self.active.lock().unwrap();
            if let Some(active) = active_guard.as_ref() {
                if active.job_id == job_id {
                    active.control.cancelled.store(true, Ordering::SeqCst);
                    if let Some(pid) = active.control.get_pid() {
                        if active.control.suspended.swap(false, Ordering::SeqCst) {
                            let _ = resume_process(pid);
                        }
                        let _ = terminate_process(pid);
                    }
                    drop(active_guard);
                    self.db
                        .update_job_status(job_id, JobStatus::Cancelled, "cancelled", None)?;
                    return ensure_job_exists(&self.db, job_id);
                }
            }
        }

        // Not actively running: clean up any scratch work dir & .part file immediately
        if let Some(ref wd) = job.work_dir {
            let _ = std::fs::remove_dir_all(wd);
        }
        let part = part_path_for(PathBuf::from(&job.output_path).as_path());
        let _ = std::fs::remove_file(part);

        self.db
            .update_job_status(job_id, JobStatus::Cancelled, "cancelled", None)?;
        ensure_job_exists(&self.db, job_id)
    }

    pub fn remove_job(&self, job_id: &str) -> EngineResult<bool> {
        let job = ensure_job_exists(&self.db, job_id)?;
        if job.status == JobStatus::Running {
            self.cancel_job(job_id)?;
        }
        if let Some(ref wd) = job.work_dir {
            let _ = std::fs::remove_dir_all(wd);
        }
        self.db.delete_job(job_id)
    }

    pub fn reorder_queue(&self, ordered_ids: &[String]) -> EngineResult<()> {
        self.db.reorder_jobs(ordered_ids)
    }

    pub fn list_jobs(&self) -> EngineResult<Vec<JobRecord>> {
        self.db.list_active_and_queued_jobs()
    }

    pub fn list_resumable_jobs(&self) -> EngineResult<Vec<JobRecord>> {
        self.db.list_resumable_jobs()
    }

    pub fn list_history(&self) -> EngineResult<Vec<JobRecord>> {
        self.db.list_history()
    }

    pub fn delete_history_item(&self, job_id: &str, delete_file: bool) -> EngineResult<bool> {
        let job = ensure_job_exists(&self.db, job_id)?;
        if delete_file {
            let out = PathBuf::from(&job.output_path);
            if out.is_file() {
                let _ = std::fs::remove_file(&out);
            }
        }
        if let Some(ref wd) = job.work_dir {
            let _ = std::fs::remove_dir_all(wd);
        }
        self.db.delete_job(job_id)
    }

    pub fn verify_history_integrity(
        &self,
        job_id: &str,
    ) -> EngineResult<IntegrityVerificationResult> {
        let job = ensure_job_exists(&self.db, job_id)?;
        let out_path = PathBuf::from(&job.output_path);
        let file_exists = out_path.is_file();
        let actual_blake3 = if file_exists {
            Some(blake3_file(&out_path)?)
        } else {
            None
        };
        let matches = match (&job.output_blake3, &actual_blake3) {
            (Some(exp), Some(act)) => exp == act,
            _ => false,
        };
        Ok(IntegrityVerificationResult {
            job_id: job.id,
            output_path: job.output_path,
            file_exists,
            expected_blake3: job.output_blake3,
            actual_blake3,
            matches,
        })
    }
}
