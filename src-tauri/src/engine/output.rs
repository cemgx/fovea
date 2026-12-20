use crate::engine::{EngineError, EngineResult, OutputMode};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSpaceInfo {
    pub path: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub required_bytes: u64,
    pub is_sufficient: bool,
    pub warning: Option<String>,
}

/// Resolve a non-overwriting output file path.
///
/// Format: `{stem}_{preset}.{ext}` -> if that or its `.part` already exists,
/// tries `{stem}_{preset} (2).{ext}`, `{stem}_{preset} (3).{ext}`, etc.
pub fn resolve_output_path(
    input_path: &Path,
    preset_label: &str,
    mode: &OutputMode,
    override_ext: Option<&str>,
) -> EngineResult<PathBuf> {
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| EngineError::InvalidPlan("Input path has no file stem".to_string()))?;

    let ext = override_ext
        .map(|e| e.trim_start_matches('.').to_string())
        .or_else(|| {
            input_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_string())
        })
        .unwrap_or_else(|| "mp4".to_string());

    let out_dir = match mode {
        OutputMode::BesideSource => input_path
            .parent()
            .ok_or_else(|| EngineError::InvalidPlan("Input path has no parent directory".to_string()))?
            .to_path_buf(),
        OutputMode::CustomDir { path } => PathBuf::from(path),
    };

    let preset_clean = preset_label.trim().to_ascii_lowercase();
    let base_name = format!("{stem}_{preset_clean}");

    for attempt in 1u32..10_000 {
        let file_name = if attempt == 1 {
            format!("{base_name}.{ext}")
        } else {
            format!("{base_name} ({attempt}).{ext}")
        };
        let candidate = out_dir.join(&file_name);
        let part_candidate = part_path_for(&candidate);
        if !candidate.exists() && !part_candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(EngineError::InvalidPlan(
        "Could not allocate unique non-overwriting output path after 10,000 attempts".to_string(),
    ))
}

/// Returns the `.part` temporary path corresponding to a final output path
/// while keeping the media extension last so FFmpeg recognizes the container format:
/// e.g. `foo_1440p.mp4` -> `foo_1440p.part.mp4`.
pub fn part_path_for(final_path: &Path) -> PathBuf {
    let stem = final_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = final_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let file_name = format!("{stem}.part.{ext}");
    match final_path.parent() {
        Some(parent) => parent.join(file_name),
        None => PathBuf::from(file_name),
    }
}

fn nearest_existing_dir(path: &Path) -> PathBuf {
    let mut cur = path.to_path_buf();
    while !cur.exists() {
        if let Some(parent) = cur.parent() {
            if parent == cur {
                break;
            }
            cur = parent.to_path_buf();
        } else {
            break;
        }
    }
    if cur.is_file() {
        cur.parent().map(|p| p.to_path_buf()).unwrap_or(cur)
    } else {
        cur
    }
}

#[cfg(windows)]
fn query_disk_space_os(dir: &Path) -> EngineResult<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    wide.push(0);

    let mut free_bytes_available: u64 = 0;
    let mut total_number_of_bytes: u64 = 0;
    let mut total_free_bytes: u64 = 0;

    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_bytes_available),
            Some(&mut total_number_of_bytes),
            Some(&mut total_free_bytes),
        )
        .map_err(|e| EngineError::Io(std::io::Error::other(format!("GetDiskFreeSpaceExW: {e}"))))?;
    }

    Ok((free_bytes_available, total_number_of_bytes))
}

#[cfg(unix)]
fn query_disk_space_os(dir: &Path) -> EngineResult<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(dir.as_os_str().as_bytes()).map_err(|e| {
        EngineError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Invalid path for statvfs: {e}"),
        ))
    })?;

    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(EngineError::Io(std::io::Error::last_os_error()));
    }

    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let free_bytes = (stat.f_bavail as u64).saturating_mul(block_size);
    let total_bytes = (stat.f_blocks as u64).saturating_mul(block_size);
    Ok((free_bytes, total_bytes))
}

#[cfg(not(any(windows, unix)))]
fn query_disk_space_os(_dir: &Path) -> EngineResult<(u64, u64)> {
    Ok((u64::MAX / 2, u64::MAX / 2))
}

pub fn check_disk_space(target_path: &Path, estimated_required_bytes: u64) -> EngineResult<DiskSpaceInfo> {
    let probe_dir = nearest_existing_dir(target_path);
    let (free_bytes, total_bytes) = query_disk_space_os(&probe_dir)?;

    // Safety headroom: 512 MiB above estimated output + scratch
    const HEADROOM_BYTES: u64 = 512 * 1024 * 1024;
    let recommended = estimated_required_bytes.saturating_add(HEADROOM_BYTES);
    let is_sufficient = free_bytes >= estimated_required_bytes;

    let warning = if !is_sufficient {
        Some(format!(
            "Insufficient free space on {}: {:.2} GB available, need at least {:.2} GB",
            probe_dir.display(),
            free_bytes as f64 / 1_073_741_824.0,
            estimated_required_bytes as f64 / 1_073_741_824.0
        ))
    } else if free_bytes < recommended {
        Some(format!(
            "Low disk headroom on {}: {:.2} GB free (recommended {:.2} GB including scratch space)",
            probe_dir.display(),
            free_bytes as f64 / 1_073_741_824.0,
            recommended as f64 / 1_073_741_824.0
        ))
    } else {
        None
    };

    Ok(DiskSpaceInfo {
        path: probe_dir.to_string_lossy().into_owned(),
        free_bytes,
        total_bytes,
        required_bytes: estimated_required_bytes,
        is_sufficient,
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn never_overwrites_existing_outputs_or_part_files() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("clip.mp4");
        fs::write(&src, b"source").unwrap();

        let p1 = resolve_output_path(&src, "1440p", &OutputMode::BesideSource, None).unwrap();
        assert_eq!(p1, dir.path().join("clip_1440p.mp4"));

        // Create clip_1440p.mp4 -> next must be clip_1440p (2).mp4
        fs::write(&p1, b"first").unwrap();
        let p2 = resolve_output_path(&src, "1440p", &OutputMode::BesideSource, None).unwrap();
        assert_eq!(p2, dir.path().join("clip_1440p (2).mp4"));

        // Create in-flight .part for (2) -> next must be (3)
        fs::write(part_path_for(&p2), b"inflight").unwrap();
        let p3 = resolve_output_path(&src, "1440p", &OutputMode::BesideSource, None).unwrap();
        assert_eq!(p3, dir.path().join("clip_1440p (3).mp4"));
    }

    #[test]
    fn resolves_custom_dir_correctly() {
        let dir = tempdir().unwrap();
        let out_dir = tempdir().unwrap();
        let src = dir.path().join("photo.png");
        fs::write(&src, b"img").unwrap();

        let mode = OutputMode::CustomDir {
            path: out_dir.path().to_string_lossy().into_owned(),
        };
        let p = resolve_output_path(&src, "4k", &mode, None).unwrap();
        assert_eq!(p, out_dir.path().join("photo_4k.png"));
    }

    #[test]
    fn disk_space_check_succeeds_on_workspace_drive() {
        let dir = tempdir().unwrap();
        let info = check_disk_space(dir.path(), 1024).unwrap();
        assert!(info.total_bytes > 0);
        assert!(info.free_bytes > 0);
        assert!(info.is_sufficient);
    }
}
