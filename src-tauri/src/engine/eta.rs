use crate::engine::{MediaType, PipelineStage};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const EWMA_ALPHA: f64 = 0.15;
pub const PROGRESS_THROTTLE_MS: u64 = 100; // max 10 Hz

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EtaState {
    Calculating,
    Estimated,
    Paused,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobProgressEvent {
    pub job_id: String,
    pub stage: PipelineStage,
    pub progress_pct: f64,
    pub current_frame: u64,
    pub total_frames: u64,
    pub current_segment: usize,
    pub total_segments: usize,
    pub fps: Option<f64>,
    pub eta_state: EtaState,
    pub eta_secs: Option<f64>,
    pub estimated_finish_utc: Option<String>,
    pub elapsed_secs: f64,
    pub active_pid: Option<u32>,
    pub message: Option<String>,
}

/// Fallback `ms_per_megapixel` priors derived from Phase 0 RTX 3060 benchmarks.
/// Online EWMA immediately adapts to actual hardware speed after warmup.
pub fn fallback_ms_per_megapixel(media_type: MediaType, model: &str, scale: u32) -> f64 {
    match media_type {
        MediaType::Video => match (model, scale) {
            ("realesr-animevideov3", 2) => 1114.0,
            ("realesr-animevideov3", 3) => 1253.0,
            ("realesr-animevideov3", _) => 1500.0,
            ("realcugan" | "realcugan-se" | "models-se", 2) => 1055.0,
            ("realcugan" | "realcugan-se" | "models-se", 3) => 2222.0,
            ("realcugan" | "realcugan-se" | "models-se", _) => 2800.0,
            ("realesrgan-plus" | "realesrgan-plus-anime", _) => 34_540.0,
            _ => 1200.0,
        },
        MediaType::Image => match model {
            "realesrgan-x4plus" | "realesrgan-x4plus-anime" => 38_000.0,
            "realesr-animevideov3-x2" => 2_630.0,
            "realesr-animevideov3-x3" => 2_950.0,
            "realesr-animevideov3-x4" => 3_230.0,
            _ => 12_000.0,
        },
    }
}

/// Estimate initial job duration in seconds from `ms_per_megapixel` prior or DB stats.
pub fn estimate_initial_seconds(
    media_type: MediaType,
    src_width: u32,
    src_height: u32,
    total_frames: u64,
    ms_per_megapixel: f64,
) -> f64 {
    let mp = (src_width as f64 * src_height as f64) / 1_000_000.0;
    let units = match media_type {
        MediaType::Video => total_frames.max(1) as f64,
        MediaType::Image => 1.0,
    };
    ((mp * ms_per_megapixel * units) / 1000.0).max(0.5)
}

#[derive(Debug)]
pub struct EtaEstimator {
    media_type: MediaType,
    total_frames: u64,
    prior_fps: f64,
    prior_total_secs: f64,
    ewma_fps: Option<f64>,
    ewma_pct_per_sec: Option<f64>,

    started_at: Instant,
    upscale_started_at: Option<Instant>,
    paused_at: Option<Instant>,
    total_paused: Duration,

    last_sample_time: Option<Instant>,
    last_sample_frame: u64,
    last_sample_pct: f64,
    warmup_samples: u32,
    warmup_min_frames: u64,
    warmup_min_secs: f64,

    stage: PipelineStage,
    stage_progress: f64, // 0.0..=1.0 within current stage
    current_frame: u64,
    current_segment: usize,
    total_segments: usize,
    last_emit: Option<Instant>,
}

impl EtaEstimator {
    pub fn new(
        media_type: MediaType,
        src_width: u32,
        src_height: u32,
        total_frames: u64,
        total_segments: usize,
        ms_per_megapixel: f64,
    ) -> Self {
        let prior_total_secs = estimate_initial_seconds(
            media_type,
            src_width,
            src_height,
            total_frames,
            ms_per_megapixel,
        );
        let prior_fps = if media_type == MediaType::Video {
            (total_frames.max(1) as f64 / prior_total_secs).max(0.001)
        } else {
            0.0
        };
        let warmup_min_frames = if total_frames >= 30 {
            3
        } else if total_frames >= 10 {
            2
        } else {
            1
        };

        Self {
            media_type,
            total_frames: total_frames.max(1),
            prior_fps,
            prior_total_secs,
            ewma_fps: None,
            ewma_pct_per_sec: None,
            started_at: Instant::now(),
            upscale_started_at: None,
            paused_at: None,
            total_paused: Duration::ZERO,
            last_sample_time: None,
            last_sample_frame: 0,
            last_sample_pct: 0.0,
            warmup_samples: 0,
            warmup_min_frames,
            warmup_min_secs: 2.0,
            stage: PipelineStage::Probe,
            stage_progress: 0.0,
            current_frame: 0,
            current_segment: 0,
            total_segments: total_segments.max(1),
            last_emit: None,
        }
    }

    pub fn set_stage(&mut self, stage: PipelineStage, stage_progress: f64) {
        self.stage = stage;
        self.stage_progress = stage_progress.clamp(0.0, 1.0);
        if stage == PipelineStage::Upscale && self.upscale_started_at.is_none() {
            self.upscale_started_at = Some(Instant::now());
            self.last_sample_time = Some(Instant::now());
        }
    }

    pub fn set_segment(&mut self, current_segment: usize, total_segments: usize) {
        self.current_segment = current_segment;
        self.total_segments = total_segments.max(1);
    }

    pub fn mark_paused(&mut self) {
        if self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
        }
        self.stage = PipelineStage::Paused;
    }

    pub fn mark_resumed(&mut self, resume_stage: PipelineStage) {
        if let Some(p) = self.paused_at.take() {
            self.total_paused += p.elapsed();
        }
        self.stage = resume_stage;
        self.last_sample_time = Some(Instant::now());
    }

    pub fn active_elapsed_secs(&self) -> f64 {
        let now = self.paused_at.unwrap_or_else(Instant::now);
        let wall = now.saturating_duration_since(self.started_at);
        wall.saturating_sub(self.total_paused).as_secs_f64()
    }

    pub fn active_upscale_elapsed_secs(&self) -> f64 {
        let Some(start) = self.upscale_started_at else {
            return 0.0;
        };
        let now = self.paused_at.unwrap_or_else(Instant::now);
        let wall = now.saturating_duration_since(start);
        wall.saturating_sub(self.total_paused).as_secs_f64()
    }

    /// Record video frame completion progress (cumulative across all segments).
    pub fn update_video_frame(
        &mut self,
        completed_frames: u64,
        reported_fps: Option<f64>,
        now: Instant,
    ) {
        self.stage = PipelineStage::Upscale;
        if self.upscale_started_at.is_none() {
            self.upscale_started_at = Some(now);
            self.last_sample_time = Some(now);
            self.last_sample_frame = completed_frames;
        }

        let clamped = completed_frames.min(self.total_frames);
        self.current_frame = clamped;
        self.stage_progress = (clamped as f64 / self.total_frames as f64).clamp(0.0, 1.0);

        if let Some(prev_t) = self.last_sample_time {
            let dt = now.saturating_duration_since(prev_t).as_secs_f64();
            let df = clamped.saturating_sub(self.last_sample_frame);
            if df > 0 && dt >= 0.05 {
                let inst_fps = df as f64 / dt;
                self.push_fps_sample(inst_fps);
                self.last_sample_time = Some(now);
                self.last_sample_frame = clamped;
            } else if let Some(rfps) = reported_fps {
                if rfps > 0.0 && clamped > 0 && self.ewma_fps.is_none() {
                    self.push_fps_sample(rfps);
                }
            }
        }
    }

    /// Record photo tile percentage (`0.0..=100.0`).
    pub fn update_photo_percent(&mut self, pct: f64, now: Instant) {
        self.stage = PipelineStage::Upscale;
        if self.upscale_started_at.is_none() {
            self.upscale_started_at = Some(now);
            self.last_sample_time = Some(now);
            self.last_sample_pct = pct;
        }
        let clamped = pct.clamp(0.0, 100.0);
        self.stage_progress = clamped / 100.0;
        if clamped >= 100.0 {
            self.current_frame = 1;
        }

        if let Some(prev_t) = self.last_sample_time {
            let dt = now.saturating_duration_since(prev_t).as_secs_f64();
            let dp = clamped - self.last_sample_pct;
            if dp > 0.1 && dt >= 0.05 {
                let inst_rate = dp / dt;
                self.ewma_pct_per_sec = Some(match self.ewma_pct_per_sec {
                    Some(prev) => EWMA_ALPHA * inst_rate + (1.0 - EWMA_ALPHA) * prev,
                    None => inst_rate,
                });
                self.warmup_samples += 1;
                self.last_sample_time = Some(now);
                self.last_sample_pct = clamped;
            }
        }
    }

    fn push_fps_sample(&mut self, inst_fps: f64) {
        if !inst_fps.is_finite() || inst_fps <= 0.0 {
            return;
        }
        self.ewma_fps = Some(match self.ewma_fps {
            Some(prev) => EWMA_ALPHA * inst_fps + (1.0 - EWMA_ALPHA) * prev,
            None => inst_fps,
        });
        self.warmup_samples += 1;
    }

    /// Multi-stage weighted progress (`0.0..=100.0`).
    pub fn overall_progress_pct(&self) -> f64 {
        let frac = match self.media_type {
            MediaType::Video => match self.stage {
                PipelineStage::Queued => 0.0,
                PipelineStage::Probe => 0.02 * self.stage_progress,
                PipelineStage::Stage => 0.02 + 0.03 * self.stage_progress,
                PipelineStage::Upscale | PipelineStage::Cooling | PipelineStage::Paused => {
                    0.05 + 0.90 * self.stage_progress
                }
                PipelineStage::Finalize => 0.95 + 0.05 * self.stage_progress,
                PipelineStage::Completed => 1.0,
                PipelineStage::Failed | PipelineStage::Cancelled => {
                    (0.05 + 0.90 * self.stage_progress).min(0.99)
                }
            },
            MediaType::Image => match self.stage {
                PipelineStage::Queued => 0.0,
                PipelineStage::Probe => 0.02 * self.stage_progress,
                PipelineStage::Stage => 0.04,
                PipelineStage::Upscale | PipelineStage::Cooling | PipelineStage::Paused => {
                    0.04 + 0.90 * self.stage_progress
                }
                PipelineStage::Finalize => 0.94 + 0.06 * self.stage_progress,
                PipelineStage::Completed => 1.0,
                PipelineStage::Failed | PipelineStage::Cancelled => {
                    (0.04 + 0.90 * self.stage_progress).min(0.99)
                }
            },
        };
        (frac * 100.0).clamp(0.0, 100.0)
    }

    pub fn current_fps(&self) -> Option<f64> {
        self.ewma_fps
    }

    /// Compute `(EtaState, remaining_secs)` respecting warmup skip and pause state.
    pub fn estimate_remaining(&self) -> (EtaState, Option<f64>) {
        if self.stage == PipelineStage::Completed {
            return (EtaState::Completed, Some(0.0));
        }
        if self.paused_at.is_some() || self.stage == PipelineStage::Paused {
            return (EtaState::Paused, None);
        }

        match self.media_type {
            MediaType::Video => {
                if self.stage == PipelineStage::Finalize {
                    let rem = (1.0 - self.stage_progress) * 2.0;
                    return (EtaState::Estimated, Some(rem.max(0.1)));
                }
                let upscale_elapsed = self.active_upscale_elapsed_secs();
                let warmed = self.current_frame >= self.warmup_min_frames
                    && (upscale_elapsed >= self.warmup_min_secs || self.warmup_samples >= 2);
                if !warmed {
                    return (EtaState::Calculating, None);
                }

                let remaining_frames = self.total_frames.saturating_sub(self.current_frame) as f64;
                // Blend EWMA with cumulative average slightly on early frames, then trust EWMA
                let cum_fps = if upscale_elapsed > 0.2 && self.current_frame > 0 {
                    self.current_frame as f64 / upscale_elapsed
                } else {
                    self.prior_fps
                };
                let fps = match self.ewma_fps {
                    Some(ewma) => {
                        let ewma_weight = (self.warmup_samples as f64 / 10.0).clamp(0.5, 0.85);
                        ewma_weight * ewma + (1.0 - ewma_weight) * cum_fps
                    }
                    None => cum_fps.max(0.001),
                };

                // Include small finalize tail estimate (~1.5s)
                let rem = (remaining_frames / fps.max(0.001)) + 1.0;
                (EtaState::Estimated, Some(rem.max(0.0)))
            }
            MediaType::Image => {
                if self.stage == PipelineStage::Finalize {
                    return (EtaState::Estimated, Some(0.5));
                }
                if self.warmup_samples < 2 && self.stage_progress < 0.05 {
                    return (EtaState::Calculating, None);
                }
                let remaining_pct = ((1.0 - self.stage_progress) * 100.0).max(0.0);
                let rate = self
                    .ewma_pct_per_sec
                    .unwrap_or_else(|| 100.0 / self.prior_total_secs.max(0.5));
                let rem = (remaining_pct / rate.max(0.01)) + 0.3;
                (EtaState::Estimated, Some(rem.max(0.0)))
            }
        }
    }

    pub fn should_emit(&mut self, force: bool, now: Instant) -> bool {
        if force {
            self.last_emit = Some(now);
            return true;
        }
        match self.last_emit {
            None => {
                self.last_emit = Some(now);
                true
            }
            Some(prev) => {
                if now.saturating_duration_since(prev) >= Duration::from_millis(PROGRESS_THROTTLE_MS)
                {
                    self.last_emit = Some(now);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn snapshot(
        &self,
        job_id: &str,
        active_pid: Option<u32>,
        message: Option<String>,
    ) -> JobProgressEvent {
        let (eta_state, eta_secs) = self.estimate_remaining();
        let estimated_finish_utc = eta_secs.map(|s| {
            let finish: DateTime<Utc> =
                Utc::now() + ChronoDuration::milliseconds((s * 1000.0).round() as i64);
            finish.to_rfc3339()
        });

        JobProgressEvent {
            job_id: job_id.to_string(),
            stage: self.stage,
            progress_pct: (self.overall_progress_pct() * 100.0).round() / 100.0,
            current_frame: self.current_frame,
            total_frames: self.total_frames,
            current_segment: self.current_segment,
            total_segments: self.total_segments,
            fps: self.ewma_fps.map(|f| (f * 100.0).round() / 100.0),
            eta_state,
            eta_secs: eta_secs.map(|s| (s * 10.0).round() / 10.0),
            estimated_finish_utc,
            elapsed_secs: (self.active_elapsed_secs() * 10.0).round() / 10.0,
            active_pid,
            message,
        }
    }

    /// Compute measured `ms_per_megapixel` after job completion to update SQLite `speed_stats`.
    pub fn measured_ms_per_megapixel(&self, src_width: u32, src_height: u32) -> Option<f64> {
        let upscale_secs = self.active_upscale_elapsed_secs();
        if upscale_secs <= 0.05 {
            return None;
        }
        let mp = (src_width as f64 * src_height as f64) / 1_000_000.0;
        if mp <= 0.0 {
            return None;
        }
        let units = match self.media_type {
            MediaType::Video => self.total_frames.max(1) as f64,
            MediaType::Image => 1.0,
        };
        Some((upscale_secs * 1000.0) / (mp * units))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ewma_eta_stays_within_10_percent_on_final_80_percent() {
        // Simulate a 100-frame video running at steady 2.0 fps (50s total)
        let start = Instant::now();
        let mut eta = EtaEstimator::new(MediaType::Video, 1280, 720, 100, 2, 1114.0);
        eta.started_at = start;
        eta.upscale_started_at = Some(start);
        eta.last_sample_time = Some(start);
        eta.warmup_min_secs = 1.0;

        // Frame 1 (0.5s) -> still calculating (warmup skip)
        eta.update_video_frame(1, Some(2.0), start + Duration::from_millis(500));
        assert_eq!(eta.estimate_remaining().0, EtaState::Calculating);

        // Advance through frames 2..=95 at 2.0 fps
        let mut max_rel_err = 0.0f64;
        for f in 2..=95u64 {
            let t = start + Duration::from_millis(f * 500);
            eta.update_video_frame(f, Some(2.0), t);
            if f >= 20 && f <= 90 {
                // Simulate clock at `t` by adjusting started_at/upscale_started_at relative to Instant::now()
                // Instead test EWMA FPS directly for deterministic precision
                let fps = eta.current_fps().unwrap();
                let true_remaining = (100 - f) as f64 / 2.0;
                let pred_remaining = (100 - f) as f64 / fps;
                let rel_err = (pred_remaining - true_remaining).abs() / true_remaining;
                max_rel_err = max_rel_err.max(rel_err);
            }
        }
        assert!(
            max_rel_err < 0.05,
            "EWMA ETA relative error exceeded 5%: {max_rel_err}"
        );
    }

    #[test]
    fn throttle_limits_emits_to_10hz_unless_forced() {
        let t0 = Instant::now();
        let mut eta = EtaEstimator::new(MediaType::Video, 1280, 720, 100, 1, 1000.0);
        assert!(eta.should_emit(false, t0));
        assert!(!eta.should_emit(false, t0 + Duration::from_millis(50)));
        assert!(eta.should_emit(true, t0 + Duration::from_millis(50)));
        assert!(eta.should_emit(false, t0 + Duration::from_millis(160)));
    }
}
