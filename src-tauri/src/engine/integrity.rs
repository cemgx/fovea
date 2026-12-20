use crate::engine::discovery::ToolPaths;
use crate::engine::probe::probe_frame_count_and_duration;
use crate::engine::process::command_no_window;
use crate::engine::{EngineError, EngineResult};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

const MMAP_THRESHOLD_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFingerprint {
    pub blake3: String,
    pub file_size: u64,
    pub mtime_utc_ns: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinalGateReport {
    pub passed: bool,
    pub src_frames: u64,
    pub dst_frames: u64,
    pub check1_frames_match: bool,
    pub src_duration_secs: f64,
    pub dst_duration_secs: f64,
    pub duration_tolerance_secs: f64,
    pub check2_duration_match: bool,
    pub check3_streamhash_match: bool,
    pub check4_decode_clean: bool,
    pub decode_stderr: String,
}

/// Compute lowercase hex BLAKE3 hash of a file.
/// Uses `update_mmap_rayon` for files > 16 MiB for multi-GB/s NVMe throughput.
pub fn blake3_file(path: &Path) -> EngineResult<String> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MMAP_THRESHOLD_BYTES {
        let mut hasher = blake3::Hasher::new();
        if hasher.update_mmap_rayon(path).is_ok() {
            return Ok(hasher.finalize().to_hex().to_string());
        }
    }

    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

pub fn file_mtime_utc_ns(path: &Path) -> EngineResult<i64> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    Ok(mtime)
}

pub fn compute_source_fingerprint(path: &Path) -> EngineResult<SourceFingerprint> {
    let meta = std::fs::metadata(path)?;
    let file_size = meta.len();
    let mtime_utc_ns = file_mtime_utc_ns(path)?;
    let blake3 = blake3_file(path)?;
    Ok(SourceFingerprint {
        blake3,
        file_size,
        mtime_utc_ns,
    })
}

pub fn verify_source_fingerprint(path: &Path, expected: &SourceFingerprint) -> EngineResult<()> {
    if !path.is_file() {
        return Err(EngineError::SourceChanged(format!(
            "Source file missing: {}",
            path.display()
        )));
    }
    let meta = std::fs::metadata(path)?;
    if meta.len() != expected.file_size {
        return Err(EngineError::SourceChanged(format!(
            "Source file size changed ({} -> {} bytes)",
            expected.file_size,
            meta.len()
        )));
    }
    let cur_mtime = file_mtime_utc_ns(path)?;
    if cur_mtime != expected.mtime_utc_ns {
        // Double-check content hash in case only timestamp was touched
        let cur_hash = blake3_file(path)?;
        if cur_hash != expected.blake3 {
            return Err(EngineError::SourceChanged(
                "Source file contents changed since job started".to_string(),
            ));
        }
        return Ok(());
    }
    let cur_hash = blake3_file(path)?;
    if cur_hash != expected.blake3 {
        return Err(EngineError::SourceChanged(
            "Source file BLAKE3 mismatch".to_string(),
        ));
    }
    Ok(())
}

/// Compute FFmpeg SHA-256 `streamhash` for audio (`0:a`) or subtitle (`0:s`) streams.
pub fn compute_stream_hash(ffmpeg: &Path, path: &Path, stream_spec: &str) -> EngineResult<String> {
    let out = command_no_window(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            stream_spec,
            "-c",
            "copy",
            "-f",
            "streamhash",
            "-hash",
            "sha256",
            "-",
        ])
        .output()?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(EngineError::IntegrityFailed(format!(
            "streamhash ({stream_spec}) failed: {}",
            stderr.trim()
        )));
    }

    Ok(String::from_utf8_lossy(&out.stdout)
        .replace("\r\n", "\n")
        .trim()
        .to_string())
}

/// Flush file buffers to disk (`FlushFileBuffers` / `sync_all`) and atomically rename
/// `tmp_path` -> `final_path`.
pub fn fsync_and_atomic_rename(tmp_path: &Path, final_path: &Path) -> EngineResult<()> {
    {
        let file = OpenOptions::new().read(true).write(true).open(tmp_path)?;
        file.sync_all()?;
    }
    if let Some(parent) = final_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // On Windows `std::fs::rename` fails if destination already exists;
    // remove destination ONLY if caller intentionally overwrites an internal segment file
    // (never happens for user final outputs because `resolve_output_path` guarantees uniqueness).
    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(tmp_path, final_path)?;
    Ok(())
}

/// Mandatory Phase 0 4-Check Final Gate before committing any upscaled video.
pub fn run_four_check_gate(
    tools: &ToolPaths,
    src_frames: u64,
    src_duration_secs: f64,
    src_avg_fps: f64,
    src_audio_hash: &str,
    src_sub_hash: &str,
    audio_streams: usize,
    subtitle_streams: usize,
    candidate_path: &Path,
) -> EngineResult<FinalGateReport> {
    run_four_check_gate_with_tolerance(
        tools,
        src_frames,
        src_duration_secs,
        src_avg_fps,
        src_audio_hash,
        src_sub_hash,
        audio_streams,
        subtitle_streams,
        candidate_path,
        None,
    )
}

/// 4-Check Final Gate with optional custom duration tolerance (used for multi-segment RIFE
/// where segment-boundary interpolation can shift total duration by a few milliseconds).
#[allow(clippy::too_many_arguments)]
pub fn run_four_check_gate_with_tolerance(
    tools: &ToolPaths,
    src_frames: u64,
    src_duration_secs: f64,
    src_avg_fps: f64,
    src_audio_hash: &str,
    src_sub_hash: &str,
    audio_streams: usize,
    subtitle_streams: usize,
    candidate_path: &Path,
    duration_tolerance_override: Option<f64>,
) -> EngineResult<FinalGateReport> {
    let ffprobe = tools
        .ffprobe
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("ffprobe.exe".to_string()))?;
    let ffmpeg = tools
        .ffmpeg
        .as_ref()
        .ok_or_else(|| EngineError::ToolNotFound("ffmpeg.exe".to_string()))?;

    // Check 1 & 2: frame count + duration
    let (dst_frames, dst_duration_secs) = probe_frame_count_and_duration(ffprobe, candidate_path)?;
    let check1_frames_match = dst_frames == src_frames;

    let fps = if src_avg_fps > 0.1 { src_avg_fps } else { 30.0 };
    let default_tol = (1.0 / fps) + 0.001;
    let duration_tolerance_secs = duration_tolerance_override
        .map(|o| o.max(default_tol))
        .unwrap_or(default_tol);
    let check2_duration_match =
        (dst_duration_secs - src_duration_secs).abs() <= duration_tolerance_secs;

    // Check 3: audio & subtitle SHA-256 streamhash exact match
    let dst_audio_hash = if audio_streams > 0 {
        compute_stream_hash(ffmpeg, candidate_path, "0:a")?
    } else {
        String::new()
    };
    let dst_sub_hash = if subtitle_streams > 0 {
        compute_stream_hash(ffmpeg, candidate_path, "0:s")?
    } else {
        String::new()
    };
    let check3_streamhash_match =
        dst_audio_hash == src_audio_hash && dst_sub_hash == src_sub_hash;

    // Check 4: VFR-safe full decode check with `-xerror`
    let dec = command_no_window(ffmpeg)
        .args(["-hide_banner", "-v", "error", "-xerror", "-i"])
        .arg(candidate_path)
        .args([
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "-1",
            "-f",
            "null",
            "-",
        ])
        .output()?;

    let decode_stderr = String::from_utf8_lossy(&dec.stderr).trim().to_string();
    let check4_decode_clean = dec.status.success() && decode_stderr.is_empty();

    let passed = check1_frames_match
        && check2_duration_match
        && check3_streamhash_match
        && check4_decode_clean;

    let report = FinalGateReport {
        passed,
        src_frames,
        dst_frames,
        check1_frames_match,
        src_duration_secs,
        dst_duration_secs,
        duration_tolerance_secs,
        check2_duration_match,
        check3_streamhash_match,
        check4_decode_clean,
        decode_stderr,
    };

    if !passed {
        return Err(EngineError::IntegrityFailed(format!(
            "4-Check Final Gate FAILED: frames={}/{} (ok={}), dur={:.4}s/{:.4}s tol={:.4}s (ok={}), streamhash_ok={}, decode_ok={} stderr='{}'",
            report.dst_frames,
            report.src_frames,
            report.check1_frames_match,
            report.dst_duration_secs,
            report.src_duration_secs,
            report.duration_tolerance_secs,
            report.check2_duration_match,
            report.check3_streamhash_match,
            report.check4_decode_clean,
            report.decode_stderr
        )));
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn blake3_and_fingerprint_detect_file_modification() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        std::fs::write(&path, b"hello fovea integrity").unwrap();

        let fp = compute_source_fingerprint(&path).unwrap();
        assert_eq!(fp.blake3.len(), 64);
        assert_eq!(fp.file_size, 21);
        assert!(verify_source_fingerprint(&path, &fp).is_ok());

        // Modify bytes of same length
        std::fs::write(&path, b"hello fovea TAMPERED!").unwrap();
        assert!(verify_source_fingerprint(&path, &fp).is_err());
    }

    #[test]
    fn fsync_and_atomic_rename_moves_file_safely() {
        let dir = tempdir().unwrap();
        let tmp = dir.path().join("seg_0000.tmp.mp4");
        let dst = dir.path().join("seg_0000.mp4");
        std::fs::write(&tmp, b"segment payload").unwrap();

        fsync_and_atomic_rename(&tmp, &dst).unwrap();
        assert!(!tmp.exists());
        assert_eq!(std::fs::read(&dst).unwrap(), b"segment payload");
    }
}
