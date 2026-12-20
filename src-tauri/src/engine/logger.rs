use chrono::Utc;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_LOG_SIZE_BYTES: u64 = 10 * 1024 * 1024; // 10 MiB rotation threshold
static LOG_MUTEX: Mutex<()> = Mutex::new(());

/// Default directory for persistent diagnostic logs (`%APPDATA%\app.fovea.desktop\logs` on Windows,
/// `~/Library/Application Support/app.fovea.desktop/logs` on macOS).
pub fn default_logs_dir() -> PathBuf {
    crate::db::Database::default_app_data_dir().join("logs")
}

/// Default log file path: `%APPDATA%\app.fovea.desktop\logs\fovea.log`.
pub fn default_log_file_path() -> PathBuf {
    default_logs_dir().join("fovea.log")
}

/// Append a single timestamped line to `path`, rotating to `.1` if file exceeds `MAX_LOG_SIZE_BYTES`.
pub fn append_log_line_to(path: &Path, level: &str, message: &str) {
    let _guard = LOG_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= MAX_LOG_SIZE_BYTES {
            let rotated = path.with_extension("log.1");
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(path, &rotated);
        }
    }

    let ts = Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
    let clean_msg = message.replace(['\r', '\n'], " ");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{ts}] [{level}] {clean_msg}");
    }
}

pub fn log_info(message: impl AsRef<str>) {
    append_log_line_to(&default_log_file_path(), "INFO", message.as_ref());
}

pub fn log_warn(message: impl AsRef<str>) {
    append_log_line_to(&default_log_file_path(), "WARN", message.as_ref());
}

pub fn log_error(message: impl AsRef<str>) {
    append_log_line_to(&default_log_file_path(), "ERROR", message.as_ref());
}

/// Ensure the logs directory exists and open it in Windows Explorer.
pub fn open_logs_folder() -> Result<(), String> {
    let dir = default_logs_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create logs directory: {e}"))?;
    let log_file = default_log_file_path();
    if !log_file.exists() {
        append_log_line_to(&log_file, "INFO", "Fovea log file initialized");
    }
    crate::hardware::system::reveal_in_explorer(&dir.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn appends_timestamped_lines_and_sanitizes_newlines() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("logs").join("fovea.log");
        append_log_line_to(&path, "INFO", "Job started\nwith details");
        append_log_line_to(&path, "ERROR", "Segment 0 failed");

        let content = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("[INFO] Job started with details"));
        assert!(lines[1].contains("[ERROR] Segment 0 failed"));
    }
}
