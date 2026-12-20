use crate::db::Database;
use crate::engine::discovery::{probe_engine_status, EngineStatus};
use crate::engine::eta::JobProgressEvent;
use crate::engine::preview::default_preview_cache_dir;
use crate::engine::probe::default_thumb_cache_dir;
use crate::engine::PipelineStage;
use crate::hardware::monitor::HardwareTelemetry;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Result of `clear_thumbnail_cache` IPC command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheClearResult {
    pub files_removed: u64,
    pub bytes_freed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedUiPrefs {
    notifications_enabled: bool,
}

/// Persisted notification preference (kept outside `db/mod.rs` so Phase 2 DB schema remains untouched).
#[derive(Clone)]
pub struct NotificationPrefs {
    enabled: Arc<AtomicBool>,
    prefs_path: PathBuf,
    notified_terminal: Arc<Mutex<HashSet<(String, &'static str)>>>,
}

impl NotificationPrefs {
    pub fn load_default() -> Self {
        let path = default_prefs_path();
        let enabled = read_prefs_from(&path).unwrap_or(true);
        Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            prefs_path: path,
            notified_terminal: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        let payload = PersistedUiPrefs {
            notifications_enabled: enabled,
        };
        if let Some(parent) = self.prefs_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&payload) {
            let _ = std::fs::write(&self.prefs_path, json);
        }
    }

    fn claim_once(&self, job_id: &str, kind: &'static str) -> bool {
        let mut set = self.notified_terminal.lock().unwrap();
        set.insert((job_id.to_string(), kind))
    }
}

fn default_prefs_path() -> PathBuf {
    crate::db::Database::default_app_data_dir().join("ui_prefs.json")
}

fn read_prefs_from(path: &Path) -> Option<bool> {
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: PersistedUiPrefs = serde_json::from_str(&raw).ok()?;
    Some(parsed.notifications_enabled)
}

fn is_turkish_locale(lang: Option<&str>) -> bool {
    let effective = lang
        .map(|s| s.to_string())
        .or_else(sys_locale::get_locale)
        .unwrap_or_else(|| "en-US".to_string());
    effective.to_ascii_lowercase().starts_with("tr")
}

fn format_elapsed_short(secs: f64, is_tr: bool) -> String {
    let total = secs.round().max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if is_tr {
        if h > 0 {
            format!("{h} sa {m} dk")
        } else if m > 0 {
            format!("{m} dk {s} sn")
        } else {
            format!("{s} sn")
        }
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// Format localized notification `(title, body)` for job completion or failure.
pub fn format_job_notification(
    stage: PipelineStage,
    file_name: &str,
    elapsed_secs: f64,
    error_message: Option<&str>,
    locale: Option<&str>,
) -> Option<(String, String)> {
    let is_tr = is_turkish_locale(locale);
    match stage {
        PipelineStage::Completed => {
            let elapsed = format_elapsed_short(elapsed_secs, is_tr);
            if is_tr {
                Some((
                    "Fovea — Yükseltme Tamamlandı".to_string(),
                    format!("{file_name} ({elapsed}) tamamlandı."),
                ))
            } else {
                Some((
                    "Fovea — Upscale Complete".to_string(),
                    format!("{file_name} finished in {elapsed}."),
                ))
            }
        }
        PipelineStage::Failed => {
            let detail = error_message.unwrap_or(if is_tr {
                "Bilinmeyen hata"
            } else {
                "Unknown error"
            });
            if is_tr {
                Some((
                    "Fovea — Yükseltme Başarısız".to_string(),
                    format!("{file_name}: {detail}"),
                ))
            } else {
                Some((
                    "Fovea — Upscale Failed".to_string(),
                    format!("{file_name}: {detail}"),
                ))
            }
        }
        _ => None,
    }
}

/// Send desktop notification via `tauri-plugin-notification` when a job completes or fails,
/// respecting `NotificationPrefs` and the user's current locale.
pub fn notify_job_terminal(
    app: &AppHandle,
    db: &Database,
    prefs: &NotificationPrefs,
    ev: &JobProgressEvent,
) {
    let kind = match ev.stage {
        PipelineStage::Completed => "completed",
        PipelineStage::Failed => "failed",
        _ => return,
    };

    if !prefs.is_enabled() {
        return;
    }
    if !prefs.claim_once(&ev.job_id, kind) {
        return;
    }

    let settings = db.get_settings().ok();
    let locale = settings.as_ref().and_then(|s| s.language.as_deref());
    let job = db.get_job(&ev.job_id).ok().flatten();
    let file_name = job
        .as_ref()
        .and_then(|j| Path::new(&j.input_path).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| ev.job_id.clone());

    let err_msg = ev
        .message
        .as_deref()
        .or_else(|| job.as_ref().and_then(|j| j.error_message.as_deref()));

    if let Some((title, body)) =
        format_job_notification(ev.stage, &file_name, ev.elapsed_secs, err_msg, locale)
    {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

// ============================================================================
// System Diagnostic Report (`get_system_report`)
// ============================================================================

#[derive(Debug, Clone)]
pub struct HostSystemInfo {
    pub os_version: String,
    pub locale: String,
    pub logical_cores: usize,
    pub total_ram_mb: u64,
}

#[cfg(windows)]
fn collect_host_system_info() -> HostSystemInfo {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    #[repr(C)]
    struct OsVersionInfoExW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
        w_service_pack_major: u16,
        w_service_pack_minor: u16,
        w_suite_mask: u16,
        w_product_type: u8,
        w_reserved: u8,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(lp_version_information: *mut OsVersionInfoExW) -> i32;
    }

    let os_version = unsafe {
        let mut info: OsVersionInfoExW = std::mem::zeroed();
        info.dw_os_version_info_size = std::mem::size_of::<OsVersionInfoExW>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            if info.dw_major_version == 10 && info.dw_build_number >= 22000 {
                format!(
                    "Windows 11 (10.0.{} Build {})",
                    info.dw_build_number, info.dw_build_number
                )
            } else {
                format!(
                    "Windows {}.{} (Build {})",
                    info.dw_major_version, info.dw_minor_version, info.dw_build_number
                )
            }
        } else {
            "Windows".to_string()
        }
    };

    let total_ram_mb = unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            mem.ullTotalPhys / (1024 * 1024)
        } else {
            0
        }
    };

    HostSystemInfo {
        os_version,
        locale: sys_locale::get_locale().unwrap_or_else(|| "unknown".to_string()),
        logical_cores: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        total_ram_mb,
    }
}

#[cfg(target_os = "macos")]
fn collect_host_system_info() -> HostSystemInfo {
    let prod_ver = std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let build_ver = std::process::Command::new("sw_vers")
        .arg("-buildVersion")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let chip = std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());

    let mut os_version = match (prod_ver, build_ver) {
        (Some(v), Some(b)) => format!("macOS {v} (Build {b})"),
        (Some(v), None) => format!("macOS {v}"),
        _ => format!("macOS ({})", std::env::consts::ARCH),
    };
    if let Some(c) = chip {
        os_version.push_str(&format!(" · {c}"));
    }

    let total_ram_mb = crate::engine::discovery::query_macos_memsize_bytes()
        .map(|b| b / (1024 * 1024))
        .unwrap_or(0);

    HostSystemInfo {
        os_version,
        locale: sys_locale::get_locale().unwrap_or_else(|| "unknown".to_string()),
        logical_cores: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        total_ram_mb,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn collect_host_system_info() -> HostSystemInfo {
    HostSystemInfo {
        os_version: std::env::consts::OS.to_string(),
        locale: sys_locale::get_locale().unwrap_or_else(|| "unknown".to_string()),
        logical_cores: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        total_ram_mb: 0,
    }
}

/// Format a clean Markdown system diagnostic report suitable for GitHub bug reports.
pub fn format_system_report(
    app_version: &str,
    host: &HostSystemInfo,
    engine: &EngineStatus,
    telemetry: &HardwareTelemetry,
) -> String {
    let mut out = String::new();
    out.push_str("## Fovea System Diagnostic Report\n\n");
    out.push_str(&format!("- **App:** Fovea v{app_version} (`app.fovea.desktop`)\n"));
    out.push_str(&format!("- **OS:** {}\n", host.os_version));
    out.push_str(&format!("- **Locale:** {}\n", host.locale));
    out.push_str(&format!("- **CPU Threads:** {}\n", host.logical_cores));
    if host.total_ram_mb > 0 {
        out.push_str(&format!(
            "- **System RAM:** {:.1} GB ({} MB)\n",
            host.total_ram_mb as f64 / 1024.0,
            host.total_ram_mb
        ));
    }

    out.push_str("\n### GPU & Hardware Telemetry\n");
    out.push_str(&format!("- **Active Device:** {}\n", telemetry.device_name));
    out.push_str(&format!(
        "- **VRAM:** {} MB / {} MB\n",
        telemetry.vram_used_mb, telemetry.vram_total_mb
    ));
    if let Some(temp) = telemetry.temp_c {
        out.push_str(&format!("- **Temperature:** {temp} °C\n"));
    }
    if let Some(clk) = telemetry.clock_mhz {
        out.push_str(&format!("- **Graphics Clock:** {clk} MHz\n"));
    }
    if telemetry.is_throttled {
        out.push_str(&format!(
            "- **Throttle Status:** THROTTLED ({})\n",
            telemetry.throttle_reason.as_deref().unwrap_or("Unknown")
        ));
    } else {
        out.push_str("- **Throttle Status:** Normal\n");
    }
    if telemetry.cpu_fallback_warning {
        out.push_str("- **CPU Fallback Warning:** ACTIVE\n");
    }

    if cfg!(target_os = "macos") {
        out.push_str("\n### Metal / GPU Devices (`system_profiler SPDisplaysDataType`)\n");
    } else {
        out.push_str("\n### Vulkan Devices (`video2x --list-devices`)\n");
    }
    if engine.devices.is_empty() {
        out.push_str("- *(none detected)*\n");
    } else {
        for dev in &engine.devices {
            let default_tag = if dev.index == engine.default_device_index {
                " *(default)*"
            } else {
                ""
            };
            let sw_tag = if dev.is_software_rasterizer {
                " [SOFTWARE RASTERIZER]"
            } else {
                ""
            };
            out.push_str(&format!(
                "- **[{}]** {}{}{} — Type: {}, Vulkan: {}, Driver: {}, ID: {}\n",
                dev.index,
                dev.name,
                default_tag,
                sw_tag,
                dev.device_type,
                dev.vulkan_version,
                dev.driver_version,
                dev.device_id
            ));
        }
    }

    out.push_str("\n### Video Encoders\n");
    out.push_str(&format!("- **Preferred:** `{}`\n", engine.preferred_encoder));
    let enc_list = if engine.available_encoders.is_empty() {
        "none".to_string()
    } else {
        engine.available_encoders.join(", ")
    };
    out.push_str(&format!("- **Available:** {enc_list}\n"));

    out.push_str("\n### Bundled / Local Tools\n");
    out.push_str(&format!(
        "- **Video2X:** {} ({})\n",
        engine.video2x_version.as_deref().unwrap_or("not found"),
        engine
            .tools
            .video2x
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string())
    ));
    out.push_str(&format!(
        "- **upscayl-bin:** {}\n",
        engine
            .tools
            .upscayl_bin
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string())
    ));
    out.push_str(&format!(
        "- **FFmpeg:** {} ({})\n",
        engine.ffmpeg_version.as_deref().unwrap_or("not found"),
        engine
            .tools
            .ffmpeg
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string())
    ));
    out.push_str(&format!(
        "- **Models Dir:** {} ({} photo models)\n",
        engine
            .tools
            .models_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".to_string()),
        engine.photo_models.len()
    ));

    if !engine.warnings.is_empty() {
        out.push_str("\n### Warnings\n");
        for w in &engine.warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }

    out
}

pub fn generate_system_report(telemetry: &HardwareTelemetry) -> Result<String, String> {
    let host = collect_host_system_info();
    let engine = probe_engine_status().map_err(|e| e.to_string())?;
    Ok(format_system_report(
        env!("CARGO_PKG_VERSION"),
        &host,
        &engine,
        telemetry,
    ))
}

// ============================================================================
// OS Utilities (`reveal_in_explorer`, `save_as_copy`, `clear_thumbnail_cache`)
// ============================================================================

/// Normalize a Windows path for `explorer.exe /select,<path>` (strips `\\?\` prefix).
pub fn normalize_windows_explorer_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    raw.strip_prefix(r"\\?\")
        .map(|s| s.to_string())
        .unwrap_or(raw)
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let p = PathBuf::from(path);
    if !p.exists() {
        return Err(format!("Path does not exist: {}", p.display()));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let resolved = std::fs::canonicalize(&p).unwrap_or(p);
        let clean = normalize_windows_explorer_path(&resolved);
        let arg = if resolved.is_dir() {
            format!("\"{clean}\"")
        } else {
            format!("/select,\"{clean}\"")
        };
        std::process::Command::new("explorer.exe")
            .raw_arg(arg)
            .spawn()
            .map_err(|e| format!("Failed to launch explorer.exe: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let resolved = std::fs::canonicalize(&p).unwrap_or(p);
        let mut cmd = std::process::Command::new("open");
        if resolved.is_dir() {
            cmd.arg(&resolved);
        } else {
            cmd.arg("-R").arg(&resolved);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to launch Finder via open: {e}"))?;
        Ok(())
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let target = if p.is_dir() {
            p
        } else {
            p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
        };
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Failed to open file manager: {e}"))?;
        Ok(())
    }
}

pub fn save_as_copy(src: &str, dst: &str) -> Result<u64, String> {
    let src_path = PathBuf::from(src);
    let dst_path = PathBuf::from(dst);

    if !src_path.is_file() {
        return Err(format!("Source file does not exist: {}", src_path.display()));
    }
    if let (Ok(cs), Ok(cd)) = (
        std::fs::canonicalize(&src_path),
        std::fs::canonicalize(&dst_path),
    ) {
        if cs == cd {
            let meta = std::fs::metadata(&src_path).map_err(|e| e.to_string())?;
            return Ok(meta.len());
        }
    }

    if let Some(parent) = dst_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create destination directory: {e}"))?;
    }

    let tmp_name = format!(
        ".fovea_copy_{}.tmp",
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = dst_path
        .parent()
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(&tmp_name));

    let bytes = std::fs::copy(&src_path, &tmp_path)
        .map_err(|e| format!("Failed to copy file: {e}"))?;

    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&tmp_path) {
        let _ = f.sync_all();
    }

    replace_file_atomic(&tmp_path, &dst_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        e
    })?;

    Ok(bytes)
}

#[cfg(windows)]
fn replace_file_atomic(tmp: &Path, dst: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let mut src_w: Vec<u16> = tmp.as_os_str().encode_wide().collect();
    src_w.push(0);
    let mut dst_w: Vec<u16> = dst.as_os_str().encode_wide().collect();
    dst_w.push(0);

    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|e| format!("MoveFileExW failed: {e}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file_atomic(tmp: &Path, dst: &Path) -> Result<(), String> {
    std::fs::rename(tmp, dst).map_err(|e| format!("rename failed: {e}"))
}

fn clear_dir_files(dir: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&path).is_ok() {
                files += 1;
                bytes += len;
            }
        }
    }
    (files, bytes)
}

pub fn clear_thumbnail_cache() -> Result<CacheClearResult, String> {
    let thumbs_dir = default_thumb_cache_dir();
    let previews_dir = default_preview_cache_dir();
    Ok(clear_cache_dirs(&[thumbs_dir.as_path(), previews_dir.as_path()]))
}

pub fn clear_cache_dirs(dirs: &[&Path]) -> CacheClearResult {
    let mut files_removed = 0u64;
    let mut bytes_freed = 0u64;
    for dir in dirs {
        let (f, b) = clear_dir_files(dir);
        files_removed += f;
        bytes_freed += b;
    }
    CacheClearResult {
        files_removed,
        bytes_freed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::discovery::{ToolPaths, VulkanDevice};
    use tempfile::tempdir;

    #[test]
    fn formats_system_report_with_all_diagnostic_sections() {
        let host = HostSystemInfo {
            os_version: "Windows 11 (10.0.26200 Build 26200)".to_string(),
            locale: "tr-TR".to_string(),
            logical_cores: 16,
            total_ram_mb: 16384,
        };
        let engine = EngineStatus {
            tools: ToolPaths {
                video2x: Some(PathBuf::from(r"C:\Tools\video2x\video2x.exe")),
                upscayl_bin: Some(PathBuf::from(r"C:\Tools\upscayl-bin\upscayl-bin.exe")),
                ffmpeg: Some(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe")),
                ffprobe: Some(PathBuf::from(r"C:\ffmpeg\bin\ffprobe.exe")),
                models_dir: Some(PathBuf::from(r"C:\Tools\models")),
            },
            video2x_version: Some("Video2X version 6.4.0".to_string()),
            ffmpeg_version: Some("ffmpeg version 8.1.1".to_string()),
            devices: vec![VulkanDevice {
                index: 0,
                name: "NVIDIA GeForce RTX 3060 Laptop GPU".to_string(),
                device_type: "Discrete GPU".to_string(),
                vulkan_version: "1.4.341".to_string(),
                driver_version: "610.352.0".to_string(),
                device_id: "0x2520".to_string(),
                is_discrete: true,
                is_software_rasterizer: false,
            }],
            default_device_index: 0,
            available_encoders: vec!["hevc_nvenc".to_string(), "h264_nvenc".to_string()],
            preferred_encoder: "hevc_nvenc".to_string(),
            video_models: vec![],
            photo_models: vec![],
            video_ready: true,
            photo_ready: true,
            warnings: vec![],
        };
        let telemetry = HardwareTelemetry {
            device_name: "NVIDIA GeForce RTX 3060 Laptop GPU".to_string(),
            is_gpu: true,
            compute_pct: 96.0,
            encode_pct: 38.0,
            cpu_pct: 9.2,
            vram_used_mb: 2240,
            vram_total_mb: 6144,
            temp_c: Some(58),
            clock_mhz: Some(210),
            is_throttled: true,
            throttle_reason: Some("SwPowerCap".to_string()),
            cpu_fallback_warning: false,
            active_pid: Some(12345),
        };

        let report = format_system_report("0.1.0", &host, &engine, &telemetry);
        assert!(report.contains("Fovea v0.1.0"));
        assert!(report.contains("Windows 11 (10.0.26200 Build 26200)"));
        assert!(report.contains("CPU Threads:** 16"));
        assert!(report.contains("NVIDIA GeForce RTX 3060 Laptop GPU"));
        assert!(report.contains("2240 MB / 6144 MB"));
        assert!(report.contains("THROTTLED (SwPowerCap)"));
        assert!(report.contains("hevc_nvenc"));
        assert!(report.contains("Video2X version 6.4.0"));
    }

    #[test]
    fn formats_localized_notifications_for_tr_and_en() {
        let (title_en, body_en) = format_job_notification(
            PipelineStage::Completed,
            "clip.mp4",
            125.0,
            None,
            Some("en-US"),
        )
        .unwrap();
        assert!(title_en.contains("Complete"));
        assert!(body_en.contains("clip.mp4"));
        assert!(body_en.contains("2m 5s"));

        let (title_tr, body_tr) = format_job_notification(
            PipelineStage::Failed,
            "video.mp4",
            10.0,
            Some("Disk dolu"),
            Some("tr-TR"),
        )
        .unwrap();
        assert!(title_tr.contains("Başarısız"));
        assert!(body_tr.contains("Disk dolu"));

        assert!(format_job_notification(PipelineStage::Upscale, "a.mp4", 1.0, None, Some("en")).is_none());
    }

    #[test]
    fn normalizes_unc_prefix_for_explorer() {
        let p = Path::new(r"\\?\C:\Users\test\my video.mp4");
        assert_eq!(normalize_windows_explorer_path(p), r"C:\Users\test\my video.mp4");
    }

    #[test]
    fn save_as_copy_and_cache_clear_work_cleanly() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("out.mp4");
        let dst = dir.path().join("saved").join("copy.mp4");
        std::fs::write(&src, b"hello fovea").unwrap();

        let n = save_as_copy(src.to_str().unwrap(), dst.to_str().unwrap()).unwrap();
        assert_eq!(n, 11);
        assert_eq!(std::fs::read(&dst).unwrap(), b"hello fovea");

        // Overwriting existing dst works atomically
        std::fs::write(&src, b"updated payload").unwrap();
        let n2 = save_as_copy(src.to_str().unwrap(), dst.to_str().unwrap()).unwrap();
        assert_eq!(n2, 15);
        assert_eq!(std::fs::read(&dst).unwrap(), b"updated payload");

        // Cache clear
        let cache = dir.path().join("thumbs");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("a.webp"), vec![1u8; 256]).unwrap();
        std::fs::write(cache.join("b.webp"), vec![2u8; 512]).unwrap();
        let res = clear_cache_dirs(&[cache.as_path()]);
        assert_eq!(res.files_removed, 2);
        assert_eq!(res.bytes_freed, 768);
    }
}
