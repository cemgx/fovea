pub mod db;
pub mod engine;
pub mod hardware;

use crate::db::{AppSettings, Database, JobRecord};
use crate::engine::discovery::{probe_engine_status, EngineStatus};
use crate::engine::eta::JobProgressEvent;
use crate::engine::logger::open_logs_folder as open_logs_folder_impl;
use crate::engine::models::{
    download_optional_model as download_optional_model_impl,
    get_optional_models as get_optional_models_impl, OptionalModelEntry,
};
use crate::engine::output::{check_disk_space as check_disk_space_impl, DiskSpaceInfo};
use crate::engine::planner::{plan_upscale as plan_upscale_impl, UpscalePlan};
use crate::engine::preview::{
    compare_models_frame_with_cancel, generate_single_frame_preview_with_cancel, ModelCompareItem,
    PreviewController, PreviewResult,
};
use crate::engine::probe::{probe_media as probe_media_impl, MediaProbe};
use crate::engine::queue::{EnqueueRequest, IntegrityVerificationResult, QueueManager};
use crate::engine::{PauseMode, PipelineStage, TargetPreset};
use crate::hardware::monitor::{HardwareMonitor, HardwareTelemetry};
use crate::hardware::system::{
    clear_thumbnail_cache as clear_thumbnail_cache_impl,
    generate_system_report,
    notify_job_terminal,
    reveal_in_explorer as reveal_in_explorer_impl,
    save_as_copy as save_as_copy_impl,
    CacheClearResult,
    NotificationPrefs,
};
use crate::hardware::taskbar::TaskbarProgress;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager, State, Theme, WebviewWindow};

pub struct AppState {
    pub db: Database,
    pub queue: QueueManager,
    pub hardware: HardwareMonitor,
    pub taskbar: TaskbarProgress,
    pub notifications: NotificationPrefs,
    pub preview: PreviewController,
}

/// Read the real Windows OS app theme preference from Registry:
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
/// (`0` = Dark, `1` = Light). Returns `true` if OS prefers Dark mode.
#[cfg(target_os = "windows")]
pub fn read_os_prefers_dark() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut value: u32 = 1; // Default to Light if key is absent
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        value == 0
    } else {
        false
    }
}

#[cfg(target_os = "macos")]
pub fn read_os_prefers_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .eq_ignore_ascii_case("dark")
        })
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn read_os_prefers_dark() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn apply_backdrop(window: &WebviewWindow, is_dark: bool) {
    // Gracefully fall back if Mica is unsupported (e.g., older Windows 10 builds).
    let _ = window_vibrancy::apply_mica(window, Some(is_dark));
}

#[cfg(target_os = "macos")]
fn apply_backdrop(window: &WebviewWindow, _is_dark: bool) {
    use window_vibrancy::{apply_vibrancy, clear_vibrancy, NSVisualEffectMaterial};
    let win = window.clone();
    let _ = window.run_on_main_thread(move || {
        let _ = clear_vibrancy(&win);
        let _ = apply_vibrancy(&win, NSVisualEffectMaterial::HudWindow, None, None);
    });
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn apply_backdrop(_window: &WebviewWindow, _is_dark: bool) {}

// ---- Phase 1 Window Commands ----

#[tauri::command]
fn show_main_window(window: WebviewWindow) -> Result<(), String> {
    window.show().map_err(|e| e.to_string())?;
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
fn get_system_theme() -> bool {
    read_os_prefers_dark()
}

#[tauri::command]
fn set_window_theme(window: WebviewWindow, dark: Option<bool>) -> Result<(), String> {
    match dark {
        Some(is_dark) => {
            let theme = if is_dark { Theme::Dark } else { Theme::Light };
            let _ = window.set_theme(Some(theme));
            apply_backdrop(&window, is_dark);
        }
        None => {
            // Reset WebView2/window override back to OS System preference
            let _ = window.set_theme(None);
            let os_dark = read_os_prefers_dark();
            apply_backdrop(&window, os_dark);
        }
    }
    Ok(())
}

#[tauri::command]
fn get_system_locale() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en-US".to_string())
}

#[tauri::command]
fn minimize_window(window: WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_maximize(window: WebviewWindow) -> Result<bool, String> {
    let currently_maximized = window.is_maximized().map_err(|e| e.to_string())?;
    if currently_maximized {
        window.unmaximize().map_err(|e| e.to_string())?;
        Ok(false)
    } else {
        window.maximize().map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[tauri::command]
fn close_window(window: WebviewWindow) -> Result<(), String> {
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
fn is_maximized(window: WebviewWindow) -> Result<bool, String> {
    window.is_maximized().map_err(|e| e.to_string())
}

// ---- Phase 2 Engine & Persistence Commands ----

#[tauri::command]
async fn get_engine_status() -> Result<EngineStatus, String> {
    tauri::async_runtime::spawn_blocking(probe_engine_status)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn probe_media(state: State<'_, AppState>, path: String) -> Result<MediaProbe, String> {
    let seg_secs = state
        .db
        .get_settings()
        .map(|s| s.segment_duration_secs.max(4) as f64)
        .unwrap_or(15.0);

    tauri::async_runtime::spawn_blocking(move || {
        let status = probe_engine_status()?;
        probe_media_impl(&status.tools, &PathBuf::from(path), None, seg_secs)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn plan_upscale(
    probe: MediaProbe,
    target_preset: String,
    model: String,
) -> Result<UpscalePlan, String> {
    let preset = TargetPreset::from_label(&target_preset).map_err(|e| e.to_string())?;
    plan_upscale_impl(&probe, preset, &model).map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_disk_space(
    path: String,
    required_bytes: u64,
) -> Result<DiskSpaceInfo, String> {
    check_disk_space_impl(&PathBuf::from(path), required_bytes).map_err(|e| e.to_string())
}

#[tauri::command]
async fn enqueue_job(
    state: State<'_, AppState>,
    request: EnqueueRequest,
) -> Result<JobRecord, String> {
    let queue = state.queue.clone();
    tauri::async_runtime::spawn_blocking(move || queue.enqueue_job(request))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_jobs(state: State<'_, AppState>) -> Result<Vec<JobRecord>, String> {
    state.queue.list_jobs().map_err(|e| e.to_string())
}

#[tauri::command]
fn reorder_jobs(state: State<'_, AppState>, ordered_ids: Vec<String>) -> Result<(), String> {
    state
        .queue
        .reorder_queue(&ordered_ids)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pause_job(
    state: State<'_, AppState>,
    job_id: String,
    mode: Option<PauseMode>,
) -> Result<JobRecord, String> {
    state
        .queue
        .pause_job(&job_id, mode.unwrap_or(PauseMode::Instant))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn resume_job(state: State<'_, AppState>, job_id: String) -> Result<JobRecord, String> {
    state.queue.resume_job(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_job(state: State<'_, AppState>, job_id: String) -> Result<JobRecord, String> {
    state.queue.cancel_job(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_job(state: State<'_, AppState>, job_id: String) -> Result<bool, String> {
    state.queue.remove_job(&job_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_resumable_jobs(state: State<'_, AppState>) -> Result<Vec<JobRecord>, String> {
    state.queue.list_resumable_jobs().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_history(state: State<'_, AppState>) -> Result<Vec<JobRecord>, String> {
    state.queue.list_history().map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_history_item(
    state: State<'_, AppState>,
    job_id: String,
    delete_file: Option<bool>,
) -> Result<bool, String> {
    state
        .queue
        .delete_history_item(&job_id, delete_file.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn verify_history_integrity(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<IntegrityVerificationResult, String> {
    let queue = state.queue.clone();
    tauri::async_runtime::spawn_blocking(move || queue.verify_history_integrity(&job_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let settings = state.db.get_settings().map_err(|e| e.to_string())?;
    let mut val = serde_json::to_value(&settings).map_err(|e| e.to_string())?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert(
            "notifications_enabled".to_string(),
            serde_json::Value::Bool(state.notifications.is_enabled()),
        );
    }
    Ok(val)
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: serde_json::Value) -> Result<(), String> {
    if let Some(notif) = settings
        .get("notifications_enabled")
        .or_else(|| settings.get("notificationsEnabled"))
        .and_then(|v| v.as_bool())
    {
        state.notifications.set_enabled(notif);
    }
    let parsed: AppSettings = serde_json::from_value(settings).map_err(|e| e.to_string())?;
    state.db.save_settings(&parsed).map_err(|e| e.to_string())
}

// ---- Phase 3 Hardware Telemetry, Preview & OS Utility Commands ----

#[tauri::command]
fn get_hardware_telemetry(state: State<'_, AppState>) -> Result<HardwareTelemetry, String> {
    Ok(state.hardware.get_latest())
}

#[tauri::command]
async fn get_system_report(state: State<'_, AppState>) -> Result<String, String> {
    let telemetry = state.hardware.get_latest();
    tauri::async_runtime::spawn_blocking(move || generate_system_report(&telemetry))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn generate_single_frame_preview(
    state: State<'_, AppState>,
    path: String,
    timestamp_secs: f64,
    target_preset: String,
    model: String,
) -> Result<PreviewResult, String> {
    let device_override = state
        .db
        .get_settings()
        .ok()
        .and_then(|s| s.selected_device_index);

    let controller = state.preview.clone();
    let token = controller.start_session();
    let token_inner = token.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        generate_single_frame_preview_with_cancel(
            &PathBuf::from(path),
            timestamp_secs,
            &target_preset,
            &model,
            device_override,
            None,
            Some(token_inner.as_ref()),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());

    controller.finish_session(&token);
    res
}

#[tauri::command]
async fn compare_models_frame(
    state: State<'_, AppState>,
    path: String,
    timestamp_secs: f64,
    target_preset: String,
) -> Result<Vec<ModelCompareItem>, String> {
    let device_override = state
        .db
        .get_settings()
        .ok()
        .and_then(|s| s.selected_device_index);

    let controller = state.preview.clone();
    let token = controller.start_session();
    let token_inner = token.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        compare_models_frame_with_cancel(
            &PathBuf::from(path),
            timestamp_secs,
            &target_preset,
            device_override,
            None,
            Some(token_inner.as_ref()),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());

    controller.finish_session(&token);
    res
}

#[tauri::command]
fn cancel_preview(state: State<'_, AppState>) -> bool {
    state.preview.cancel_active()
}

#[tauri::command]
fn open_logs_folder() -> Result<(), String> {
    open_logs_folder_impl()
}

#[tauri::command]
fn get_optional_models() -> Result<Vec<OptionalModelEntry>, String> {
    Ok(get_optional_models_impl())
}

#[tauri::command]
async fn download_optional_model(
    model_id: String,
    accepted_license: bool,
) -> Result<OptionalModelEntry, String> {
    tauri::async_runtime::spawn_blocking(move || {
        download_optional_model_impl(&model_id, accepted_license)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    reveal_in_explorer_impl(&path)
}

#[tauri::command]
async fn save_as_copy(src: String, dst: String) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || save_as_copy_impl(&src, &dst))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn clear_thumbnail_cache() -> Result<CacheClearResult, String> {
    tauri::async_runtime::spawn_blocking(clear_thumbnail_cache_impl)
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            // Create the main window from tauri.conf.json, enabling native macOS
            // TitleBarStyle::Overlay + traffic lights while keeping frameless mode on Windows.
            if app.get_webview_window("main").is_none() {
                if let Some(cfg) = app.config().app.windows.first() {
                    #[allow(unused_mut)]
                    let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), cfg)?;
                    #[cfg(target_os = "macos")]
                    {
                        builder = builder
                            .decorations(true)
                            .title_bar_style(tauri::TitleBarStyle::Overlay)
                            .hidden_title(true);
                    }
                    let _ = builder.build()?;
                }
            }

            let db_path = app
                .path()
                .app_data_dir()
                .map(|dir| dir.join("fovea.db"))
                .unwrap_or_else(|_| Database::default_db_path());

            let db =
                Database::open_at(&db_path).expect("failed to initialize Fovea SQLite database");

            let selected_device = db.get_settings().ok().and_then(|s| s.selected_device_index);
            let hardware = HardwareMonitor::new(None);
            let notifications = NotificationPrefs::load_default();

            #[cfg(windows)]
            let taskbar = app
                .get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| TaskbarProgress::new_for_hwnd(h.0 as isize))
                .unwrap_or_else(TaskbarProgress::noop);
            #[cfg(not(windows))]
            let taskbar = TaskbarProgress::noop();

            hardware.start_background_loop(app.handle().clone(), selected_device);

            let app_handle = app.handle().clone();
            let hw_cb = hardware.clone();
            let tb_cb = taskbar.clone();
            let notif_cb = notifications.clone();
            let db_cb = db.clone();
            let on_progress = Arc::new(move |ev: JobProgressEvent| {
                let is_paused = matches!(ev.stage, PipelineStage::Paused | PipelineStage::Cooling);
                let active_pid = match ev.stage {
                    PipelineStage::Completed
                    | PipelineStage::Failed
                    | PipelineStage::Cancelled
                    | PipelineStage::Cooling
                    | PipelineStage::Queued => None,
                    _ => ev.active_pid,
                };
                hw_cb.set_active_job_state(active_pid, is_paused);
                tb_cb.update_from_event(&ev);
                notify_job_terminal(&app_handle, &db_cb, &notif_cb, &ev);
                let _ = app_handle.emit("job-progress", &ev);
            });
            let queue = QueueManager::with_hardware(db.clone(), hardware.clone(), on_progress);

            app.manage(AppState {
                db,
                queue,
                hardware,
                taskbar,
                notifications,
                preview: PreviewController::new(),
            });

            if let Some(window) = app.get_webview_window("main") {
                let is_dark = read_os_prefers_dark();
                apply_backdrop(&window, is_dark);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            show_main_window,
            get_system_theme,
            set_window_theme,
            get_system_locale,
            minimize_window,
            toggle_maximize,
            close_window,
            is_maximized,
            get_engine_status,
            probe_media,
            plan_upscale,
            check_disk_space,
            enqueue_job,
            list_jobs,
            reorder_jobs,
            pause_job,
            resume_job,
            cancel_job,
            remove_job,
            list_resumable_jobs,
            list_history,
            delete_history_item,
            verify_history_integrity,
            get_settings,
            save_settings,
            get_hardware_telemetry,
            get_system_report,
            generate_single_frame_preview,
            compare_models_frame,
            cancel_preview,
            open_logs_folder,
            get_optional_models,
            download_optional_model,
            reveal_in_explorer,
            save_as_copy,
            clear_thumbnail_cache,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Fovea Tauri application");
}
