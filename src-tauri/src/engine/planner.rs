use crate::engine::probe::{display_dimensions, MediaProbe};
use crate::engine::{EngineError, EngineResult, MediaType, TargetPreset};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetOption {
    pub preset: TargetPreset,
    pub label: String,
    pub enabled: bool,
    pub target_coded_width: u32,
    pub target_coded_height: u32,
    pub target_display_width: u32,
    pub target_display_height: u32,
    pub scale_ratio: f64,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpscalePlan {
    pub media_type: MediaType,
    pub target_preset: TargetPreset,
    pub target_label: String,
    pub source_coded_width: u32,
    pub source_coded_height: u32,
    pub source_display_width: u32,
    pub source_display_height: u32,
    pub source_short_edge: u32,
    pub target_coded_width: u32,
    pub target_coded_height: u32,
    pub target_display_width: u32,
    pub target_display_height: u32,
    pub scale_ratio: f64,
    pub model: String,
    pub processor: String,
    /// Native integer scale factor passed to Video2X (`-s`) or `upscayl-bin` (`-s`).
    pub engine_scale: u32,
    /// Native model scale (`-z` for `upscayl-bin`).
    pub model_native_scale: u32,
    pub engine_output_width: u32,
    pub engine_output_height: u32,
    pub needs_lanczos_downscale: bool,
    pub estimated_output_bytes: u64,
    pub estimated_scratch_bytes: u64,
    pub warnings: Vec<String>,
    pub target_options: Vec<TargetOption>,
}

/// Round any dimension to an even integer using `(v + 1) & !1`.
/// Even inputs stay unchanged; odd inputs round up by 1 to the next even number.
#[inline]
pub fn round_even(v: u32) -> u32 {
    let clamped = v.max(2);
    (clamped + 1) & !1
}

/// Valid integer scaling factors for each model under Video2X 6.4.0 / `upscayl-bin`.
pub fn valid_scales_for_model(media_type: MediaType, model: &str) -> (&'static str, &'static [u32], u32) {
    match media_type {
        MediaType::Video => match model {
            "realesrgan-plus" | "realesrgan-plus-anime" => ("realesrgan", &[4], 4),
            "realesr-animevideov3" => ("realesrgan", &[2, 3, 4], 2),
            "realcugan" | "realcugan-se" | "models-se" => ("realcugan", &[2, 3, 4], 2),
            "realcugan-pro" | "models-pro" => ("realcugan", &[2, 3], 2),
            "realcugan-nose" | "models-nose" => ("realcugan", &[2], 2),
            _ => ("realesrgan", &[2, 3, 4], 2),
        },
        MediaType::Image => match model {
            "realesrgan-x4plus" | "realesrgan-x4plus-anime" => ("upscayl-bin", &[2, 3, 4], 4),
            "realesr-animevideov3-x2" => ("upscayl-bin", &[2], 2),
            "realesr-animevideov3-x3" => ("upscayl-bin", &[3], 3),
            "realesr-animevideov3-x4" => ("upscayl-bin", &[4], 4),
            _ => ("upscayl-bin", &[2, 3, 4], 4),
        },
    }
}

/// Pick the smallest valid integer scale `>= required_ratio` (clamped to max valid scale).
pub fn choose_engine_scale(valid_scales: &[u32], required_ratio: f64) -> u32 {
    for &s in valid_scales {
        if (s as f64) + 1e-6 >= required_ratio {
            return s;
        }
    }
    *valid_scales.last().unwrap_or(&4)
}

pub fn build_target_options(
    coded_w: u32,
    coded_h: u32,
    rotation: i32,
) -> Vec<TargetOption> {
    let (disp_w, disp_h) = display_dimensions(coded_w, coded_h, rotation);
    let source_short_edge = disp_w.min(disp_h);

    TargetPreset::ALL
        .iter()
        .map(|&preset| {
            let target_short = preset.short_edge();
            let enabled = target_short > source_short_edge;
            let scale_ratio = target_short as f64 / source_short_edge.max(1) as f64;

            let target_coded_width = round_even((coded_w as f64 * scale_ratio).round() as u32);
            let target_coded_height = round_even((coded_h as f64 * scale_ratio).round() as u32);
            let (target_display_width, target_display_height) =
                display_dimensions(target_coded_width, target_coded_height, rotation);

            let warning = if enabled && scale_ratio > 4.0 + 1e-6 {
                Some(format!(
                    "Target {} requires {:.2}x scaling (>4x); output may look soft or show AI artifacts",
                    preset.label(),
                    scale_ratio
                ))
            } else {
                None
            };

            TargetOption {
                preset,
                label: preset.label().to_string(),
                enabled,
                target_coded_width,
                target_coded_height,
                target_display_width,
                target_display_height,
                scale_ratio,
                warning,
            }
        })
        .collect()
}

pub fn plan_upscale_from_dims(
    media_type: MediaType,
    coded_w: u32,
    coded_h: u32,
    rotation: i32,
    file_size: u64,
    duration_secs: f64,
    has_b_frames: i32,
    is_open_gop: bool,
    target_preset: TargetPreset,
    model: &str,
) -> EngineResult<UpscalePlan> {
    if coded_w == 0 || coded_h == 0 {
        return Err(EngineError::InvalidPlan(
            "Source dimensions must be non-zero".to_string(),
        ));
    }

    let (disp_w, disp_h) = display_dimensions(coded_w, coded_h, rotation);
    let source_short_edge = disp_w.min(disp_h);
    let target_options = build_target_options(coded_w, coded_h, rotation);

    let chosen = target_options
        .iter()
        .find(|o| o.preset == target_preset)
        .ok_or_else(|| EngineError::InvalidPlan("Invalid target preset".to_string()))?
        .clone();

    if !chosen.enabled {
        return Err(EngineError::InvalidPlan(format!(
            "Target {} ({}px short edge) is not larger than source short edge ({}px)",
            chosen.label,
            target_preset.short_edge(),
            source_short_edge
        )));
    }

    let (processor, valid_scales, default_native_scale) = valid_scales_for_model(media_type, model);
    let engine_scale = choose_engine_scale(valid_scales, chosen.scale_ratio);
    let model_native_scale = match media_type {
        MediaType::Image if model.starts_with("realesrgan-x4plus") => 4,
        _ => engine_scale.max(default_native_scale),
    };

    let engine_output_width = coded_w.saturating_mul(engine_scale);
    let engine_output_height = coded_h.saturating_mul(engine_scale);

    let needs_lanczos_downscale = engine_output_width != chosen.target_coded_width
        || engine_output_height != chosen.target_coded_height;

    let mut warnings = Vec::new();
    if let Some(w) = &chosen.warning {
        warnings.push(w.clone());
    }
    if chosen.scale_ratio > engine_scale as f64 + 1e-6 {
        warnings.push(format!(
            "Model '{}' max native scale is {}x; remaining {:.2}x will use Lanczos scaling",
            model,
            engine_scale,
            chosen.scale_ratio / engine_scale as f64
        ));
    }

    // Conservative disk estimates (output + scratch headroom)
    let pixel_growth = (chosen.target_coded_width as f64 * chosen.target_coded_height as f64)
        / (coded_w as f64 * coded_h as f64).max(1.0);
    let estimated_output_bytes = match media_type {
        MediaType::Image => ((file_size as f64 * pixel_growth * 1.5).max(1_048_576.0)) as u64,
        MediaType::Video => {
            let by_size = (file_size as f64 * pixel_growth.sqrt() * 2.2) as u64;
            let by_bitrate = (duration_secs.max(1.0) * 2_500_000.0) as u64; // ~20 Mbps HEVC upper bound
            by_size.max(by_bitrate)
        }
    };

    let estimated_scratch_bytes = match media_type {
        MediaType::Image => {
            if needs_lanczos_downscale {
                estimated_output_bytes * 2
            } else {
                estimated_output_bytes
            }
        }
        MediaType::Video => {
            // Committed segments + concat temp + 1 lossless B=0 staged segment if safe path
            let stage_overhead = if has_b_frames > 0 || is_open_gop {
                128 * 1024 * 1024 // ~128 MiB per active lossless segment
            } else {
                file_size
            };
            estimated_output_bytes * 2 + stage_overhead
        }
    };

    Ok(UpscalePlan {
        media_type,
        target_preset,
        target_label: chosen.label,
        source_coded_width: coded_w,
        source_coded_height: coded_h,
        source_display_width: disp_w,
        source_display_height: disp_h,
        source_short_edge,
        target_coded_width: chosen.target_coded_width,
        target_coded_height: chosen.target_coded_height,
        target_display_width: chosen.target_display_width,
        target_display_height: chosen.target_display_height,
        scale_ratio: chosen.scale_ratio,
        model: model.to_string(),
        processor: processor.to_string(),
        engine_scale,
        model_native_scale,
        engine_output_width,
        engine_output_height,
        needs_lanczos_downscale,
        estimated_output_bytes,
        estimated_scratch_bytes,
        warnings,
        target_options,
    })
}

pub fn plan_upscale(
    probe: &MediaProbe,
    target_preset: TargetPreset,
    model: &str,
) -> EngineResult<UpscalePlan> {
    plan_upscale_from_dims(
        probe.media_type,
        probe.coded_width,
        probe.coded_height,
        probe.rotation,
        probe.file_size,
        probe.duration_secs,
        probe.has_b_frames,
        probe.is_open_gop,
        target_preset,
        model,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_odd_dimensions_to_even_and_preserves_even() {
        assert_eq!(round_even(1279), 1280);
        assert_eq!(round_even(1280), 1280);
        assert_eq!(round_even(853), 854);
        assert_eq!(round_even(1), 2);
        assert_eq!(round_even(0), 2);
    }

    #[test]
    fn disables_targets_not_larger_than_source_short_edge() {
        let opts = build_target_options(1920, 1080, 0);
        assert!(!opts[0].enabled); // 720p disabled
        assert!(!opts[1].enabled); // 1080p disabled
        assert!(opts[2].enabled); // 1440p enabled
        assert!(opts[3].enabled); // 4k enabled
    }

    #[test]
    fn handles_portrait_and_rotated_short_edge_correctly() {
        // Portrait 1080x1920: short edge = 1080 -> 1440p target is 1440x2560
        let plan = plan_upscale_from_dims(
            MediaType::Video,
            1080,
            1920,
            0,
            5_000_000,
            8.0,
            2,
            false,
            TargetPreset::P1440,
            "realesr-animevideov3",
        )
        .unwrap();
        assert_eq!(plan.source_short_edge, 1080);
        assert_eq!(plan.target_coded_width, 1440);
        assert_eq!(plan.target_coded_height, 2560);
        assert_eq!(plan.engine_scale, 2);
        assert!(plan.needs_lanczos_downscale);

        // Landscape coded 1280x720 with rotation 90 -> display 720x1280, short edge = 720
        let rot_plan = plan_upscale_from_dims(
            MediaType::Video,
            1280,
            720,
            90,
            4_000_000,
            8.0,
            0,
            false,
            TargetPreset::P1440,
            "realesr-animevideov3",
        )
        .unwrap();
        assert_eq!(rot_plan.source_short_edge, 720);
        assert_eq!(rot_plan.target_coded_width, 2560);
        assert_eq!(rot_plan.target_coded_height, 1440);
        assert_eq!(rot_plan.target_display_width, 1440);
        assert_eq!(rot_plan.target_display_height, 2560);
        assert_eq!(rot_plan.engine_scale, 2);
        assert!(!rot_plan.needs_lanczos_downscale);
    }

    #[test]
    fn enforces_video2x_realesrgan_plus_4x_only_constraint() {
        // 720p -> 1440p with realesrgan-plus must use -s 4 and Lanczos downscale
        let plan = plan_upscale_from_dims(
            MediaType::Video,
            1280,
            720,
            0,
            5_000_000,
            10.0,
            0,
            false,
            TargetPreset::P1440,
            "realesrgan-plus",
        )
        .unwrap();
        assert_eq!(plan.engine_scale, 4);
        assert_eq!(plan.engine_output_width, 5120);
        assert_eq!(plan.engine_output_height, 2880);
        assert!(plan.needs_lanczos_downscale);
    }

    #[test]
    fn warns_when_scale_exceeds_4x() {
        // 360p -> 4K (2160p) is 6.0x
        let plan = plan_upscale_from_dims(
            MediaType::Video,
            640,
            360,
            0,
            1_000_000,
            5.0,
            0,
            false,
            TargetPreset::P4K,
            "realesr-animevideov3",
        )
        .unwrap();
        assert!(plan.scale_ratio > 4.0);
        assert!(!plan.warnings.is_empty());
        assert_eq!(plan.engine_scale, 4);
        assert!(plan.needs_lanczos_downscale);
    }

    #[test]
    fn odd_source_853x480_to_720p_rounds_to_1280x720_even() {
        let plan = plan_upscale_from_dims(
            MediaType::Video,
            853,
            480,
            0,
            2_000_000,
            8.0,
            2,
            false,
            TargetPreset::P720,
            "realesr-animevideov3",
        )
        .unwrap();
        assert_eq!(plan.target_coded_width % 2, 0);
        assert_eq!(plan.target_coded_height % 2, 0);
        assert_eq!(plan.target_coded_width, 1280);
        assert_eq!(plan.target_coded_height, 720);
    }
}
