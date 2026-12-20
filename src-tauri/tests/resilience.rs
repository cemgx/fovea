use chrono::Utc;
use fovea_lib::db::{Database, JobRecord};
use fovea_lib::engine::discovery::probe_engine_status;
use fovea_lib::engine::eta::JobProgressEvent;
use fovea_lib::engine::integrity::{blake3_file, compute_stream_hash, run_four_check_gate};
use fovea_lib::engine::output::check_disk_space;
use fovea_lib::engine::pipeline::{run_job_pipeline, JobControl};
use fovea_lib::engine::planner::plan_upscale;
use fovea_lib::engine::probe::probe_media;
use fovea_lib::engine::process::{command_no_window, terminate_process};
use fovea_lib::engine::queue::{EnqueueRequest, QueueManager};
use fovea_lib::engine::{JobStatus, MediaType, OutputMode, TargetPreset};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resilience_mid_segment_hard_kill_and_crash_recovery() {
    let status = probe_engine_status().expect("engine discovery");
    assert!(status.video_ready, "video tools not ready: {:?}", status.warnings);
    let ffmpeg = status.tools.ffmpeg.as_ref().expect("ffmpeg required");

    let tmp = tempdir().unwrap();
    let db_path = tmp.path().join("resilience_kill.db");
    let db = Database::open_at(&db_path).unwrap();

    // Configure 4s segments so an 8s clip splits cleanly into 2 segments
    let mut settings = db.get_settings().unwrap();
    settings.segment_duration_secs = 4;
    settings.prevent_sleep = false;
    db.save_settings(&settings).unwrap();

    // Generate an 8s 320x180 15fps H.264 clip (120 frames, B-frames=2, AAC audio, 2 segments)
    let input_path = tmp.path().join("two_seg_bf2.mp4");
    let gen = command_no_window(ffmpeg)
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=15:duration=8",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=8",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "20",
            "-bf",
            "2",
            "-g",
            "60",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
        ])
        .arg(&input_path)
        .output()
        .expect("ffmpeg sample generation");
    assert!(
        gen.status.success(),
        "Failed to generate 2-segment sample: {}",
        String::from_utf8_lossy(&gen.stderr)
    );

    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&out_dir).unwrap();

    let latest_pid = Arc::new(AtomicU32::new(0));
    let latest_seg = Arc::new(AtomicU32::new(0));
    let pid_cb = latest_pid.clone();
    let seg_cb = latest_seg.clone();
    let cb = Arc::new(move |ev: JobProgressEvent| {
        pid_cb.store(ev.active_pid.unwrap_or(0), Ordering::SeqCst);
        seg_cb.store(ev.current_segment as u32, Ordering::SeqCst);
    });

    let queue = QueueManager::new(db.clone(), cb);

    let enqueued = queue
        .enqueue_job(EnqueueRequest {
            input_path: input_path.to_string_lossy().into_owned(),
            target_preset: "720p".to_string(),
            model: Some("realesr-animevideov3".to_string()),
            output_mode: Some(OutputMode::CustomDir {
                path: out_dir.to_string_lossy().into_owned(),
            }),
            device_index: Some(status.default_device_index),
            codec: Some(status.preferred_encoder.clone()),
            quality_cq: Some(24),
            interpolate_fps: None,
            denoise_level: None,
            quiet_mode: Some(false),
            max_temp_c: None,
        })
        .expect("enqueue 2-segment job");

    assert!(
        enqueued.total_segments >= 2,
        "Expected >=2 segments, got {}",
        enqueued.total_segments
    );

    // Wait for segment 0 to commit and segment 1's child process to become active, then hard-kill it!
    let wait_deadline = Instant::now() + Duration::from_secs(90);
    let mut killed_pid = None;
    while Instant::now() < wait_deadline {
        let segs = db.list_segments(&enqueued.id).unwrap_or_default();
        let seg0_committed = segs
            .iter()
            .any(|s| s.seg_index == 0 && s.status == "committed" && s.blake3.is_some());
        if seg0_committed {
            let pid = latest_pid.load(Ordering::SeqCst);
            let cur_seg = latest_seg.load(Ordering::SeqCst);
            if pid != 0 && cur_seg >= 2 {
                if terminate_process(pid).is_ok() {
                    killed_pid = Some(pid);
                    break;
                }
            }
        }
        if let Ok(Some(j)) = db.get_job(&enqueued.id) {
            if matches!(j.status, JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled) {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert!(
        killed_pid.is_some(),
        "Expected to hard-kill Video2X child process mid-segment 1"
    );

    // Wait for QueueManager worker to observe the crashed child and mark the job Failed
    let fail_deadline = Instant::now() + Duration::from_secs(30);
    let mut crashed_job = None;
    while Instant::now() < fail_deadline {
        if let Ok(Some(j)) = db.get_job(&enqueued.id) {
            if j.status != JobStatus::Running {
                crashed_job = Some(j);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let crashed_job = crashed_job.expect("job should transition out of Running after hard-kill");
    assert_eq!(
        crashed_job.status,
        JobStatus::Failed,
        "Hard-killed job should transition to Failed for resumable crash recovery"
    );

    // Verify segment 0 BLAKE3 is intact in SQLite and on disk
    let segs_after_kill = db.list_segments(&enqueued.id).unwrap();
    let seg0 = segs_after_kill
        .iter()
        .find(|s| s.seg_index == 0)
        .expect("segment 0 record missing");
    assert_eq!(seg0.status, "committed");
    let seg0_expected_b3 = seg0.blake3.clone().expect("segment 0 blake3 missing");
    let seg0_updated_at_before = seg0.updated_at.clone();
    let seg0_file = PathBuf::from(&seg0.output_path);
    assert!(seg0_file.is_file(), "committed segment 0 file missing on disk");
    assert_eq!(
        blake3_file(&seg0_file).unwrap(),
        seg0_expected_b3,
        "segment 0 BLAKE3 must match SQLite after hard-kill"
    );

    // Job must surface as resumable
    let resumable = queue.list_resumable_jobs().unwrap();
    assert!(
        resumable.iter().any(|j| j.id == enqueued.id),
        "Crashed job with committed segment 0 must be listed as resumable"
    );

    // Resume the job and wait for clean completion
    queue.resume_job(&enqueued.id).expect("resume crashed job");

    let finish_deadline = Instant::now() + Duration::from_secs(90);
    let mut final_job = None;
    while Instant::now() < finish_deadline {
        if let Ok(Some(j)) = db.get_job(&enqueued.id) {
            if matches!(j.status, JobStatus::Completed | JobStatus::Failed) {
                final_job = Some(j);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let final_job = final_job.expect("resumed job did not reach terminal state");
    assert_eq!(
        final_job.status,
        JobStatus::Completed,
        "Resumed job failed: {:?}",
        final_job.error_message
    );

    // Verify segment 0 was skipped on resume (its committed row updated_at did not change!)
    let segs_after_resume = db.list_segments(&enqueued.id).unwrap();
    let seg0_after = segs_after_resume
        .iter()
        .find(|s| s.seg_index == 0)
        .unwrap();
    assert_eq!(
        seg0_after.updated_at, seg0_updated_at_before,
        "Committed segment 0 should have been skipped on resume, not re-encoded"
    );

    // Verify 4-Check Final Gate & BLAKE3 integrity on final output
    let final_out = PathBuf::from(&final_job.output_path);
    assert!(final_out.is_file(), "Final output missing after resume");

    let src_audio_hash = compute_stream_hash(ffmpeg, &input_path, "0:a").unwrap();
    let gate = run_four_check_gate(
        &status.tools,
        final_job.src_frames,
        final_job.src_duration_secs,
        final_job.src_fps,
        &src_audio_hash,
        "",
        final_job.src_audio_streams,
        0,
        &final_out,
    )
    .expect("4-Check Final Gate failed after crash-recovery resume");
    assert!(gate.passed);
    assert_eq!(gate.dst_frames, gate.src_frames);

    let verify = queue.verify_history_integrity(&enqueued.id).unwrap();
    assert!(verify.file_exists);
    assert!(verify.matches);

    println!(
        "[RESILIENCE KILL+RESUME PASS] killed_pid={:?} seg0_skipped=true frames={}/{} gate=PASS blake3=MATCH",
        killed_pid, gate.dst_frames, gate.src_frames
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resilience_corrupt_and_zero_byte_files_return_clean_errors() {
    let status = probe_engine_status().expect("engine discovery");
    let tmp = tempdir().unwrap();

    // 1. 0-byte .mp4 file
    let zero_path = tmp.path().join("empty_zero.mp4");
    std::fs::write(&zero_path, b"").unwrap();

    // 2. Random-bytes corrupt .mp4 file (deterministic pseudo-random payload)
    let corrupt_path = tmp.path().join("corrupt_random.mp4");
    let mut noise = vec![0u8; 8192];
    let mut x: u64 = 0xDEAD_BEEF_CAFE_BABE;
    for b in &mut noise {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *b = (x >> 33) as u8;
    }
    std::fs::write(&corrupt_path, &noise).unwrap();

    // probe_media must return clean Err without panicking
    let err_zero = probe_media(&status.tools, &zero_path, None, 15.0).unwrap_err();
    assert!(!err_zero.to_string().is_empty());

    let err_corrupt = probe_media(&status.tools, &corrupt_path, None, 15.0).unwrap_err();
    assert!(!err_corrupt.to_string().is_empty());

    // enqueue_job must also return clean Err without panicking or inserting broken rows
    let db = Database::open_at(&tmp.path().join("corrupt_test.db")).unwrap();
    let noop_cb = Arc::new(|_ev: JobProgressEvent| {});
    let queue = QueueManager::new(db.clone(), noop_cb);

    for bad_path in [&zero_path, &corrupt_path] {
        let res = queue.enqueue_job(EnqueueRequest {
            input_path: bad_path.to_string_lossy().into_owned(),
            target_preset: "1080p".to_string(),
            model: Some("realesr-animevideov3".to_string()),
            output_mode: Some(OutputMode::BesideSource),
            device_index: None,
            codec: None,
            quality_cq: None,
            interpolate_fps: None,
            denoise_level: None,
            quiet_mode: None,
            max_temp_c: None,
        });
        assert!(res.is_err(), "enqueue_job should reject {}", bad_path.display());
    }

    assert!(
        queue.list_jobs().unwrap().is_empty(),
        "No jobs should be inserted for corrupt inputs"
    );
}

#[test]
fn resilience_full_disk_guard_rejects_excessive_space_request() {
    let tmp = tempdir().unwrap();
    let impossible_bytes = u64::MAX / 2;
    let info = check_disk_space(tmp.path(), impossible_bytes).expect("disk space query");
    assert!(!info.is_sufficient, "Must reject request exceeding free space");
    assert!(info.required_bytes > info.free_bytes);
    assert!(
        info.warning
            .as_deref()
            .unwrap_or("")
            .contains("Insufficient free space"),
        "Expected clear insufficient disk space warning, got: {:?}",
        info.warning
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Requires a local rotated phone video sample via FOVEA_REAL_VIDEO_SAMPLE"]
async fn resilience_real_phone_video_e2e_rotation_and_gate() {
    let status = probe_engine_status().expect("engine discovery");
    assert!(status.video_ready, "video tools not ready: {:?}", status.warnings);

    let input = PathBuf::from(
        std::env::var("FOVEA_REAL_VIDEO_SAMPLE")
            .expect("Set FOVEA_REAL_VIDEO_SAMPLE to a local rotated phone video path"),
    );
    assert!(
        input.is_file(),
        "Sample video missing: {}",
        input.display()
    );

    let tmp = tempdir().unwrap();
    let db = Database::open_at(&tmp.path().join("phone_e2e.db")).unwrap();
    let thumb_dir = tmp.path().join("thumbs");

    let probe = probe_media(&status.tools, &input, Some(&thumb_dir), 15.0).unwrap();
    assert_eq!(probe.media_type, MediaType::Video);

    let plan = plan_upscale(&probe, TargetPreset::P720, "realesr-animevideov3").unwrap();
    let out_path = tmp.path().join("phone_sample_720p.mp4");
    let now = Utc::now().to_rfc3339();
    let pts_json = probe
        .pts_90k
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .unwrap();

    let job = JobRecord {
        id: "resilience-wa-414".to_string(),
        status: JobStatus::Running,
        media_type: MediaType::Video,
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
        src_pts_json: pts_json,
        total_segments: probe.segment_splits.len().max(1),
        completed_segments: 0,
        progress: 0.0,
        stage: "probe".to_string(),
        work_dir: Some(tmp.path().join("work_wa").to_string_lossy().into_owned()),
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
        denoise_level: Some("light".to_string()),
        quiet_mode: false,
        max_temp_c: Some(80),
    };
    db.insert_job(&job).unwrap();

    let events: Arc<Mutex<Vec<JobProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let ev_sink = events.clone();
    let cb = Arc::new(move |ev: JobProgressEvent| {
        ev_sink.lock().unwrap().push(ev);
    });

    let done = run_job_pipeline(&db, &status.tools, &job, 15, Arc::new(JobControl::new()), cb)
        .await
        .expect("WhatsApp video e2e pipeline failed");

    // 1. 4-Check Final Gate PASS + exact 414/414 frames + identical audio SHA-256 streamhash
    let gate = done.final_gate.expect("FinalGateReport missing");
    assert!(gate.passed, "4-Check Final Gate must pass");
    assert_eq!(gate.src_frames, 414);
    assert_eq!(gate.dst_frames, 414);
    assert!(gate.check1_frames_match);
    assert!(gate.check2_duration_match);
    assert!(gate.check3_streamhash_match);
    assert!(gate.check4_decode_clean);

    // 2. -90 degree rotation preserved
    let out_probe = probe_media(&status.tools, &done.output_path, None, 15.0).unwrap();
    assert_eq!(
        out_probe.rotation, -90,
        "Output video must preserve -90 degree rotation"
    );
    assert_eq!(out_probe.nb_frames, 414);

    // 3. BLAKE3 integrity PASS
    let rehashed = blake3_file(&done.output_path).unwrap();
    assert_eq!(done.output_blake3, rehashed);

    println!(
        "[RESILIENCE WHATSAPP E2E PASS] frames={}/{} rot={} deg audio_hash=MATCH gate=PASS blake3={}",
        gate.dst_frames,
        gate.src_frames,
        out_probe.rotation,
        &done.output_blake3[..16]
    );
}
