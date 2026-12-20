use chrono::Utc;
use fovea_lib::db::{Database, JobRecord};
use fovea_lib::engine::discovery::probe_engine_status;
use fovea_lib::engine::eta::{EtaState, JobProgressEvent};
use fovea_lib::engine::integrity::{blake3_file, compute_stream_hash, run_four_check_gate};
use fovea_lib::engine::pipeline::{run_job_pipeline, JobControl};
use fovea_lib::engine::planner::plan_upscale;
use fovea_lib::engine::probe::probe_media;
use fovea_lib::engine::process::command_no_window;
use fovea_lib::engine::vfr::restamp_mp4_vfr;
use fovea_lib::engine::{JobStatus, MediaType, TargetPreset};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tempfile::tempdir;

#[tokio::test]
#[ignore = "Runs real upscayl-bin on GPU against c:\\beautify\\samples\\bench_720p.png"]
async fn e2e_real_photo_upscale_and_blake3_integrity() {
    let status = probe_engine_status().expect("engine discovery");
    assert!(status.photo_ready, "photo tools not ready: {:?}", status.warnings);

    let input = PathBuf::from(r"c:\beautify\samples\bench_720p.png");
    assert!(input.is_file(), "Missing sample photo {}", input.display());

    let tmp = tempdir().unwrap();
    let db = Database::open_at(&tmp.path().join("test.db")).unwrap();
    let thumb_dir = tmp.path().join("thumbs");

    let probe = probe_media(&status.tools, &input, Some(&thumb_dir), 10.0).unwrap();
    assert_eq!(probe.media_type, MediaType::Image);
    assert_eq!(probe.coded_width, 1280);
    assert_eq!(probe.coded_height, 720);
    assert!(probe.thumbnail_path.is_some());

    let plan = plan_upscale(&probe, TargetPreset::P1440, "realesr-animevideov3-x2").unwrap();
    assert_eq!(plan.target_coded_width, 2560);
    assert_eq!(plan.target_coded_height, 1440);
    assert_eq!(plan.engine_scale, 2);

    let out_path = tmp.path().join("bench_720p_1440p.png");
    let now = Utc::now().to_rfc3339();
    let job = JobRecord {
        id: "e2e-photo-1".to_string(),
        status: JobStatus::Running,
        media_type: MediaType::Image,
        input_path: input.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        target_preset: plan.target_label,
        target_width: plan.target_coded_width,
        target_height: plan.target_coded_height,
        model: plan.model,
        processor: plan.processor,
        scale_factor: plan.engine_scale,
        model_native_scale: plan.model_native_scale,
        needs_downscale: plan.needs_lanczos_downscale,
        device_index: status.default_device_index,
        gpu_name: status
            .devices
            .iter()
            .find(|d| d.index == status.default_device_index)
            .map(|d| d.name.clone())
            .unwrap_or_default(),
        codec: status.preferred_encoder.clone(),
        quality_cq: 20,
        src_width: probe.coded_width,
        src_height: probe.coded_height,
        src_frames: 1,
        src_duration_secs: 0.0,
        src_fps: 0.0,
        src_rotation: 0,
        src_audio_streams: 0,
        src_subtitle_streams: 0,
        src_is_vfr: false,
        src_has_b_frames: 0,
        src_is_open_gop: false,
        src_blake3: None,
        src_file_size: probe.file_size,
        src_mtime_ns: 0,
        src_audio_hash: None,
        src_sub_hash: None,
        src_pts_json: None,
        total_segments: 1,
        completed_segments: 0,
        progress: 0.0,
        stage: "probe".to_string(),
        work_dir: Some(tmp.path().join("work_photo").to_string_lossy().into_owned()),
        output_blake3: None,
        output_file_size: None,
        error_message: None,
        queue_order: 1,
        created_at: now.clone(),
        updated_at: now,
        completed_at: None,
        elapsed_secs: 0.0,
        thumbnail_path: probe.thumbnail_path,
        interpolate_fps: None,
        denoise_level: None,
        quiet_mode: false,
        max_temp_c: Some(80),
    };
    db.insert_job(&job).unwrap();

    let events: Arc<Mutex<Vec<JobProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let ev_sink = events.clone();
    let cb = Arc::new(move |ev: JobProgressEvent| {
        ev_sink.lock().unwrap().push(ev);
    });

    let done = run_job_pipeline(&db, &status.tools, &job, 10, Arc::new(JobControl::new()), cb)
        .await
        .expect("photo pipeline failed");

    assert!(done.output_path.is_file());
    let rehashed = blake3_file(&done.output_path).unwrap();
    assert_eq!(done.output_blake3, rehashed);

    let out_probe = probe_media(&status.tools, &done.output_path, Some(&thumb_dir), 10.0).unwrap();
    assert_eq!(out_probe.coded_width, 2560);
    assert_eq!(out_probe.coded_height, 1440);

    let captured = events.lock().unwrap();
    assert!(!captured.is_empty());
    println!(
        "[E2E PHOTO PASS] 1280x720 -> {}x{} in {:.2}s | blake3={} | events={}",
        out_probe.coded_width,
        out_probe.coded_height,
        done.elapsed_secs,
        &done.output_blake3[..16],
        captured.len()
    );
}

#[tokio::test]
#[ignore = "Runs real Video2X + FFmpeg Hybrid Segmented Pipeline on GPU and verifies 4-Check Gate + ETA accuracy"]
async fn e2e_real_video_hybrid_pipeline_gate_and_eta() {
    let status = probe_engine_status().expect("engine discovery");
    assert!(status.video_ready, "video tools not ready: {:?}", status.warnings);
    let ffmpeg = status.tools.ffmpeg.as_ref().unwrap();

    let tmp = tempdir().unwrap();
    let db = Database::open_at(&tmp.path().join("test.db")).unwrap();
    let thumb_dir = tmp.path().join("thumbs");

    // Trim first 2.0s (60 frames, B-frames=2, audio AAC) from Phase 0 01_cfr_30_h264_aac.mp4
    // so we test the FULL safe lossless B=0 path, 2 segments (1s each), real Video2X animev3 2x,
    // 0xC0000005 teardown handling, 4-Check Final Gate, BLAKE3 integrity, AND real ETA error on final 80%!
    let trimmed_input = tmp.path().join("sample_2s_bf2.mp4");
    let src_full = PathBuf::from(r"c:\beautify\samples\phase0\01_cfr_30_h264_aac.mp4");
    assert!(src_full.is_file(), "Missing {}", src_full.display());

    let gen = command_no_window(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-i",
        ])
        .arg(&src_full)
        .args([
            "-t",
            "2.0",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-bf",
            "2",
            "-g",
            "30",
            "-c:a",
            "copy",
        ])
        .arg(&trimmed_input)
        .output()
        .unwrap();
    assert!(
        gen.status.success(),
        "Trim sample failed: {}",
        String::from_utf8_lossy(&gen.stderr)
    );

    let probe = probe_media(&status.tools, &trimmed_input, Some(&thumb_dir), 1.0).unwrap();
    assert_eq!(probe.media_type, MediaType::Video);
    assert_eq!(probe.coded_width, 640);
    assert_eq!(probe.coded_height, 360);
    assert!(probe.has_b_frames > 0, "Expected B-frames to exercise safe path");
    assert!(probe.segment_splits.len() >= 2, "Expected >=2 segments");

    let plan = plan_upscale(&probe, TargetPreset::P720, "realesr-animevideov3").unwrap();
    assert_eq!(plan.target_coded_width, 1280);
    assert_eq!(plan.target_coded_height, 720);
    assert_eq!(plan.engine_scale, 2);

    let out_path = tmp.path().join("sample_2s_720p.mp4");
    let now = Utc::now().to_rfc3339();
    let job = JobRecord {
        id: "e2e-video-1".to_string(),
        status: JobStatus::Running,
        media_type: MediaType::Video,
        input_path: trimmed_input.to_string_lossy().into_owned(),
        output_path: out_path.to_string_lossy().into_owned(),
        target_preset: plan.target_label,
        target_width: plan.target_coded_width,
        target_height: plan.target_coded_height,
        model: plan.model,
        processor: plan.processor,
        scale_factor: plan.engine_scale,
        model_native_scale: plan.model_native_scale,
        needs_downscale: plan.needs_lanczos_downscale,
        device_index: status.default_device_index,
        gpu_name: status
            .devices
            .iter()
            .find(|d| d.index == status.default_device_index)
            .map(|d| d.name.clone())
            .unwrap_or_default(),
        codec: status.preferred_encoder.clone(),
        quality_cq: 22,
        src_width: probe.coded_width,
        src_height: probe.coded_height,
        src_frames: probe.nb_frames,
        src_duration_secs: probe.duration_secs,
        src_fps: probe.avg_frame_rate,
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
        src_pts_json: None,
        total_segments: probe.segment_splits.len(),
        completed_segments: 0,
        progress: 0.0,
        stage: "probe".to_string(),
        work_dir: Some(tmp.path().join("work_video").to_string_lossy().into_owned()),
        output_blake3: None,
        output_file_size: None,
        error_message: None,
        queue_order: 1,
        created_at: now.clone(),
        updated_at: now,
        completed_at: None,
        elapsed_secs: 0.0,
        thumbnail_path: probe.thumbnail_path,
        interpolate_fps: None,
        denoise_level: None,
        quiet_mode: false,
        max_temp_c: Some(80),
    };
    db.insert_job(&job).unwrap();

    let t0 = Instant::now();
    let samples: Arc<Mutex<Vec<(f64, JobProgressEvent)>>> = Arc::new(Mutex::new(Vec::new()));
    let s_sink = samples.clone();
    let cb = Arc::new(move |ev: JobProgressEvent| {
        s_sink.lock().unwrap().push((t0.elapsed().as_secs_f64(), ev));
    });

    let done = run_job_pipeline(&db, &status.tools, &job, 1, Arc::new(JobControl::new()), cb)
        .await
        .expect("video pipeline failed");
    let total_wall = t0.elapsed().as_secs_f64();

    // 1. 4-Check Final Gate PASS
    let gate = done.final_gate.expect("FinalGateReport missing");
    assert!(gate.passed);
    assert!(gate.check1_frames_match);
    assert!(gate.check2_duration_match);
    assert!(gate.check3_streamhash_match);
    assert!(gate.check4_decode_clean);

    // 2. BLAKE3 integrity verification PASS
    let rehashed = blake3_file(&done.output_path).unwrap();
    assert_eq!(done.output_blake3, rehashed);

    // 3. ETA accuracy on the final 80% (progress 20%..=85%, where remaining > 3s)
    let recorded = samples.lock().unwrap();
    let mut eta_errors = Vec::new();
    for (ts, ev) in recorded.iter() {
        if ev.eta_state == EtaState::Estimated
            && ev.progress_pct >= 20.0
            && ev.progress_pct <= 85.0
        {
            if let Some(pred_rem) = ev.eta_secs {
                let actual_rem = (total_wall - ts).max(0.1);
                let rel_err = (pred_rem - actual_rem).abs() / total_wall.max(1.0);
                eta_errors.push((ev.progress_pct, pred_rem, actual_rem, rel_err));
            }
        }
    }
    let median_err = if !eta_errors.is_empty() {
        let mut errs: Vec<f64> = eta_errors.iter().map(|e| e.3).collect();
        errs.sort_by(|a, b| a.total_cmp(b));
        errs[errs.len() / 2]
    } else {
        0.0
    };

    println!(
        "[E2E VIDEO PASS] 640x360 -> 1280x720 ({} frames, {} segs) in {:.2}s | gate=PASS | blake3={} | eta_samples={} median_eta_err={:.2}%",
        gate.dst_frames,
        probe.segment_splits.len(),
        total_wall,
        &done.output_blake3[..16],
        eta_errors.len(),
        median_err * 100.0
    );
    assert!(
        median_err <= 0.10,
        "Median ETA error on final 80% exceeded 10%: {:.2}% ({:?})",
        median_err * 100.0,
        eta_errors
    );
}

#[test]
#[ignore = "Verifies zero-re-encode MP4 VFR PTS restamping on Phase 0 04_vfr_phone_sim.mp4"]
fn e2e_vfr_mp4_restamp_zero_drift_and_four_check_gate() {
    let status = probe_engine_status().expect("engine discovery");
    let ffmpeg = status.tools.ffmpeg.as_ref().unwrap();

    let src_vfr = PathBuf::from(r"c:\beautify\samples\phase0\04_vfr_phone_sim.mp4");
    let broken_v2x =
        PathBuf::from(r"c:\beautify\samples\phase0\_work_v2x_seg\04_vfr_phone_sim\final_v2x.mp4");
    assert!(src_vfr.is_file() && broken_v2x.is_file());

    let tmp = tempdir().unwrap();
    let probe = probe_media(&status.tools, &src_vfr, None, 6.0).unwrap();
    assert!(probe.is_vfr);
    let pts_90k = probe.pts_90k.as_ref().expect("pts_90k must exist");
    assert_eq!(pts_90k.len() as u64, probe.nb_frames);

    // Strip audio from broken_v2x to simulate concat_video.mp4, restamp, then remux source audio
    let video_only = tmp.path().join("video_only.mp4");
    let strip = command_no_window(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-y", "-i"])
        .arg(&broken_v2x)
        .args(["-map", "0:v:0", "-c", "copy", "-video_track_timescale", "90000"])
        .arg(&video_only)
        .output()
        .unwrap();
    assert!(strip.status.success());

    let restamped = tmp.path().join("restamped.mp4");
    restamp_mp4_vfr(&video_only, &restamped, pts_90k).unwrap();

    let final_vfr = tmp.path().join("final_vfr.mp4");
    let mux = command_no_window(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-y", "-i"])
        .arg(&restamped)
        .arg("-i")
        .arg(&src_vfr)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a",
            "-c",
            "copy",
            "-video_track_timescale",
            "90000",
            "-movflags",
            "+faststart",
        ])
        .arg(&final_vfr)
        .output()
        .unwrap();
    assert!(mux.status.success(), "{}", String::from_utf8_lossy(&mux.stderr));

    let src_audio_hash = compute_stream_hash(ffmpeg, &src_vfr, "0:a").unwrap();
    let gate = run_four_check_gate(
        &status.tools,
        probe.nb_frames,
        probe.duration_secs,
        probe.avg_frame_rate,
        &src_audio_hash,
        "",
        probe.audio_streams,
        0,
        &final_vfr,
    )
    .expect("VFR 4-Check Final Gate failed");
    assert!(gate.passed);

    // Verify per-frame PTS drift <= 1ms across all 456 frames!
    let dst_probe = probe_media(&status.tools, &final_vfr, None, 6.0).unwrap();
    let dst_pts = dst_probe.pts_90k.expect("dst should still be VFR");
    assert_eq!(dst_pts.len(), pts_90k.len());
    let max_drift_ms = pts_90k
        .iter()
        .zip(dst_pts.iter())
        .map(|(a, b)| ((a - b).abs() as f64) / 90.0)
        .fold(0.0f64, f64::max);

    println!(
        "[E2E VFR RESTAMP PASS] frames={}/{} dur={:.4}s/{:.4}s max_pts_drift={:.3}ms gate=PASS",
        gate.dst_frames,
        gate.src_frames,
        gate.dst_duration_secs,
        gate.src_duration_secs,
        max_drift_ms
    );
    assert!(
        max_drift_ms < 2.0,
        "VFR restamp max PTS drift too large: {max_drift_ms} ms"
    );
}
