use crate::engine::discovery::VulkanDevice;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;
use tauri::{AppHandle, Emitter};

/// Live GPU/CPU telemetry payload emitted on the `hardware-telemetry` Tauri event
/// and returned by the `get_hardware_telemetry` IPC command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareTelemetry {
    pub device_name: String,
    pub is_gpu: bool,
    pub compute_pct: f64,
    pub encode_pct: f64,
    pub cpu_pct: f64,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub temp_c: Option<u32>,
    pub clock_mhz: Option<u32>,
    pub is_throttled: bool,
    pub throttle_reason: Option<String>,
    pub cpu_fallback_warning: bool,
    pub active_pid: Option<u32>,
}

impl Default for HardwareTelemetry {
    fn default() -> Self {
        Self {
            device_name: "Unknown GPU".to_string(),
            is_gpu: false,
            compute_pct: 0.0,
            encode_pct: 0.0,
            cpu_pct: 0.0,
            vram_used_mb: 0,
            vram_total_mb: 0,
            temp_c: None,
            clock_mhz: None,
            is_throttled: false,
            throttle_reason: None,
            cpu_fallback_warning: false,
            active_pid: None,
        }
    }
}

/// Parsed fields of a Windows PDH `\GPU Engine(*)\Utilization Percentage` instance name.
///
/// Example:
/// `pid_23608_luid_0x00000000_0x0000fd02_phys_0_eng_0_engtype_3D`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdhGpuInstance {
    pub pid: u32,
    pub luid: String,
    pub engtype: String,
}

/// Parse a Windows PDH `\GPU Engine(*)` instance name case-insensitively.
pub fn parse_pdh_gpu_instance(name: &str) -> Option<PdhGpuInstance> {
    let lower = name.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("pid_")?;
    let luid_marker = "_luid_";
    let luid_pos = rest.find(luid_marker)?;
    let pid = rest[..luid_pos].parse::<u32>().ok()?;

    let after_luid = &rest[luid_pos + 1..]; // starts with "luid_0x..."
    let phys_pos = after_luid.find("_phys_")?;
    let luid = after_luid[..phys_pos].to_string();
    if !luid.starts_with("luid_0x") {
        return None;
    }

    let engtype_marker = "_engtype_";
    let eng_pos = after_luid.find(engtype_marker)?;
    let engtype = after_luid[eng_pos + engtype_marker.len()..].to_string();
    if engtype.is_empty() {
        return None;
    }

    Some(PdhGpuInstance { pid, luid, engtype })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdhGpuAggregation {
    pub compute_pct: f64,
    pub encode_pct: f64,
    pub decode_pct: f64,
    pub pid_gpu_max: f64,
}

/// Aggregate PDH `\GPU Engine(*)\Utilization Percentage` samples following the
/// Phase 0 validated Task Manager algorithm:
/// - Filter by `target_luid` (if present) and `target_pid` (if present).
/// - Sum per lowercase `engtype`.
/// - `compute_pct = max(sum["3d"], sum["compute*"], sum["cuda"])` (Vulkan compute on NVIDIA reports under `engtype_3D`!).
/// - `encode_pct = sum["videoencode*"]`.
/// - `decode_pct = sum["videodecode*"]`.
/// - `pid_gpu_max = max(all engtype sums)`.
pub fn aggregate_pdh_samples(
    samples: &[(String, f64)],
    target_pid: Option<u32>,
    target_luid: Option<&str>,
) -> PdhGpuAggregation {
    let luid_filter = target_luid.map(|s| s.to_ascii_lowercase());
    let mut by_engtype: HashMap<String, f64> = HashMap::new();

    for (raw_name, val) in samples {
        if !val.is_finite() || *val < 0.0 {
            continue;
        }
        let Some(inst) = parse_pdh_gpu_instance(raw_name) else {
            continue;
        };
        if let Some(pid) = target_pid {
            if inst.pid != pid {
                continue;
            }
        }
        if let Some(ref want_luid) = luid_filter {
            if inst.luid != *want_luid {
                continue;
            }
        }
        *by_engtype.entry(inst.engtype).or_insert(0.0) += *val;
    }

    let mut sum_3d = 0.0f64;
    let mut sum_compute = 0.0f64;
    let mut sum_cuda = 0.0f64;
    let mut sum_encode = 0.0f64;
    let mut sum_decode = 0.0f64;
    let mut pid_max = 0.0f64;

    for (eng, total) in &by_engtype {
        let clamped = total.clamp(0.0, 100.0);
        if clamped > pid_max {
            pid_max = clamped;
        }
        if eng == "3d" {
            sum_3d += total;
        } else if eng.starts_with("compute") {
            sum_compute += total;
        } else if eng.starts_with("cuda") {
            sum_cuda += total;
        } else if eng.starts_with("videoencode") {
            sum_encode += total;
        } else if eng.starts_with("videodecode") {
            sum_decode += total;
        }
    }

    PdhGpuAggregation {
        compute_pct: sum_3d.max(sum_compute).max(sum_cuda).clamp(0.0, 100.0),
        encode_pct: sum_encode.clamp(0.0, 100.0),
        decode_pct: sum_decode.clamp(0.0, 100.0),
        pid_gpu_max: pid_max.clamp(0.0, 100.0),
    }
}

/// Pure helper for per-PID CPU % using `GetProcessTimes` 100ns deltas.
pub fn compute_cpu_percent(
    delta_proc_100ns: u64,
    delta_wall_100ns: u64,
    logical_cores: usize,
) -> f64 {
    if delta_wall_100ns == 0 || logical_cores == 0 {
        return 0.0;
    }
    let denom = (delta_wall_100ns as f64) * (logical_cores as f64);
    ((delta_proc_100ns as f64 / denom) * 100.0).clamp(0.0, 100.0)
}

// ---- NVML Throttle Reasons Bitmask Constants ----
pub const NVML_CLKS_THROTTLE_REASON_GPU_IDLE: u64 = 0x0000_0000_0000_0001;
pub const NVML_CLKS_THROTTLE_REASON_SW_POWER_CAP: u64 = 0x0000_0000_0000_0004;
pub const NVML_CLKS_THROTTLE_REASON_HW_SLOWDOWN: u64 = 0x0000_0000_0000_0008;
pub const NVML_CLKS_THROTTLE_REASON_SW_THERMAL_SLOWDOWN: u64 = 0x0000_0000_0000_0020;
pub const NVML_CLKS_THROTTLE_REASON_HW_THERMAL_SLOWDOWN: u64 = 0x0000_0000_0000_0040;
pub const NVML_CLKS_THROTTLE_REASON_HW_POWER_BRAKE_SLOWDOWN: u64 = 0x0000_0000_0000_0080;

/// Decode NVML `current_clocks_throttle_reasons` bitmask + graphics clock to detect
/// power/thermal/hardware clock clamping below 400 MHz under load (or non-idle).
pub fn decode_nvml_throttle(
    reasons: u64,
    clock_mhz: u32,
    under_load: bool,
) -> (bool, Option<String>) {
    let mut active = Vec::new();
    if (reasons & NVML_CLKS_THROTTLE_REASON_SW_POWER_CAP) != 0 {
        active.push("SwPowerCap");
    }
    if (reasons & NVML_CLKS_THROTTLE_REASON_HW_SLOWDOWN) != 0 {
        active.push("HwSlowdown");
    }
    if (reasons & NVML_CLKS_THROTTLE_REASON_HW_THERMAL_SLOWDOWN) != 0 {
        active.push("HwThermalSlowdown");
    }
    if (reasons & NVML_CLKS_THROTTLE_REASON_SW_THERMAL_SLOWDOWN) != 0 {
        active.push("SwThermalSlowdown");
    }
    if (reasons & NVML_CLKS_THROTTLE_REASON_HW_POWER_BRAKE_SLOWDOWN) != 0 {
        active.push("HwPowerBrake");
    }

    if active.is_empty() {
        return (false, None);
    }

    let is_idle_bit = (reasons & NVML_CLKS_THROTTLE_REASON_GPU_IDLE) != 0;
    let clamped_low = clock_mhz > 0 && clock_mhz < 400;

    if clamped_low && (under_load || !is_idle_bit) {
        (true, Some(active.join(" + ")))
    } else {
        (false, None)
    }
}

/// 2-Layer CPU-Fallback Detector (Phase 0 Section B.4):
/// - Layer 1: pre-flight software rasterizer check from `discovery.rs` (`is_software_rasterizer`).
/// - Layer 2: runtime telemetry guard — after a 5s warmup, if for 5 consecutive 1s ticks
///   `pid_gpu_max < 2.0% && pid_cpu_pct > 25.0%`, trigger `cpu_fallback_warning = true`.
#[derive(Debug, Clone)]
pub struct CpuFallbackDetector {
    pre_flight_software_rasterizer: bool,
    tracked_pid: Option<u32>,
    warmup_ticks: u32,
    consecutive_fallback_ticks: u32,
    runtime_triggered: bool,
}

impl CpuFallbackDetector {
    pub const WARMUP_TICKS: u32 = 5;
    pub const REQUIRED_CONSECUTIVE_TICKS: u32 = 5;
    pub const GPU_IDLE_THRESHOLD_PCT: f64 = 2.0;
    pub const CPU_HIGH_THRESHOLD_PCT: f64 = 25.0;

    pub fn new(pre_flight_software_rasterizer: bool) -> Self {
        Self {
            pre_flight_software_rasterizer,
            tracked_pid: None,
            warmup_ticks: 0,
            consecutive_fallback_ticks: 0,
            runtime_triggered: false,
        }
    }

    pub fn set_pre_flight_software_rasterizer(&mut self, is_sw: bool) {
        self.pre_flight_software_rasterizer = is_sw;
    }

    /// Advance the state machine by one 1-second tick. Returns whether the warning is active.
    pub fn tick(
        &mut self,
        active_pid: Option<u32>,
        is_paused: bool,
        pid_gpu_max: f64,
        pid_cpu_pct: f64,
    ) -> bool {
        if active_pid != self.tracked_pid {
            self.tracked_pid = active_pid;
            self.warmup_ticks = 0;
            self.consecutive_fallback_ticks = 0;
            self.runtime_triggered = false;
        }

        if active_pid.is_none() || is_paused {
            return self.is_warning();
        }

        self.warmup_ticks = self.warmup_ticks.saturating_add(1);
        if self.warmup_ticks <= Self::WARMUP_TICKS {
            return self.is_warning();
        }

        if pid_gpu_max < Self::GPU_IDLE_THRESHOLD_PCT
            && pid_cpu_pct > Self::CPU_HIGH_THRESHOLD_PCT
        {
            self.consecutive_fallback_ticks = self.consecutive_fallback_ticks.saturating_add(1);
            if self.consecutive_fallback_ticks >= Self::REQUIRED_CONSECUTIVE_TICKS {
                self.runtime_triggered = true;
            }
        } else {
            self.consecutive_fallback_ticks = 0;
            self.runtime_triggered = false;
        }

        self.is_warning()
    }

    pub fn is_warning(&self) -> bool {
        self.pre_flight_software_rasterizer || self.runtime_triggered
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Parse `ps -o %cpu= -p <pid>` output on Unix/macOS and normalize across logical CPU cores.
pub fn parse_ps_cpu_percent(stdout: &str, logical_cores: usize) -> f64 {
    let raw = stdout.trim().parse::<f64>().unwrap_or(0.0);
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    let cores = logical_cores.max(1) as f64;
    (raw / cores).clamp(0.0, 100.0)
}

/// Parse `ps -o rss= -p <pid>` output (kilobytes) into megabytes.
pub fn parse_ps_rss_mb(stdout: &str) -> u64 {
    stdout
        .trim()
        .parse::<u64>()
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

// ============================================================================
// Windows Native Backends (DXGI + PDH + GetProcessTimes + Dynamic NVML)
// ============================================================================

#[cfg(windows)]
mod platform_backend {
    use super::*;
    use std::ffi::{c_char, c_void, CStr};
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, Interface, PCSTR, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, FILETIME, FreeLibrary, HMODULE};
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
        DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
    };
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    const PDH_CSTATUS_VALID_DATA: u32 = 0;
    const PDH_CSTATUS_NEW_DATA: u32 = 1;

    pub struct DxgiAdapterHandle {
        pub name: String,
        pub luid: String,
        pub is_software: bool,
        pub dedicated_vram_mb: u64,
        pub device_id: u32,
        adapter3: Option<IDXGIAdapter3>,
    }

    impl DxgiAdapterHandle {
        /// Query local VRAM `(used_mb, total_mb)` via `IDXGIAdapter3::QueryVideoMemoryInfo`.
        pub fn query_vram_mb(&self) -> (u64, u64) {
            if let Some(ref a3) = self.adapter3 {
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                let hr = unsafe {
                    a3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                };
                if hr.is_ok() {
                    let used_mb = info.CurrentUsage / (1024 * 1024);
                    let total_mb = if self.dedicated_vram_mb > 0 {
                        self.dedicated_vram_mb
                    } else {
                        info.Budget / (1024 * 1024)
                    };
                    return (used_mb, total_mb);
                }
            }
            (0, self.dedicated_vram_mb)
        }
    }

    fn parse_hex_device_id(s: &str) -> Option<u32> {
        let trimmed = s.trim();
        let hex = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        u32::from_str_radix(hex, 16).ok()
    }

    /// Enumerate DXGI adapters via `CreateDXGIFactory1` -> `EnumAdapters1` -> `GetDesc1`
    /// and resolve the matching target GPU LUID + `IDXGIAdapter3` handle.
    pub fn resolve_dxgi_adapter(preferred: Option<&VulkanDevice>) -> Option<DxgiAdapterHandle> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
        let mut adapters = Vec::new();
        let mut idx = 0u32;

        loop {
            let adapter = match unsafe { factory.EnumAdapters1(idx) } {
                Ok(a) => a,
                Err(_) => break,
            };
            idx += 1;

            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end])
                .trim()
                .to_string();
            let luid = format!(
                "luid_0x{:08x}_0x{:08x}",
                desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
            );
            let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0;
            let dedicated_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
            let adapter3 = adapter.cast::<IDXGIAdapter3>().ok();

            adapters.push(DxgiAdapterHandle {
                name,
                luid,
                is_software,
                dedicated_vram_mb,
                device_id: desc.DeviceId,
                adapter3,
            });
        }

        if adapters.is_empty() {
            return None;
        }

        // 1. Match preferred VulkanDevice by DeviceId (e.g. 0x2520)
        if let Some(pref) = preferred {
            if let Some(want_dev_id) = parse_hex_device_id(&pref.device_id) {
                if let Some(pos) = adapters
                    .iter()
                    .position(|a| !a.is_software && a.device_id == want_dev_id)
                {
                    return Some(adapters.swap_remove(pos));
                }
            }
            // 2. Match by name substring
            let want_lower = pref.name.to_ascii_lowercase();
            if let Some(pos) = adapters.iter().position(|a| {
                let al = a.name.to_ascii_lowercase();
                al == want_lower || al.contains(&want_lower) || want_lower.contains(&al)
            }) {
                return Some(adapters.swap_remove(pos));
            }
        }

        // 3. Fallback: hardware adapter with largest dedicated VRAM (prefers discrete dGPU)
        let best_idx = adapters
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.is_software)
            .max_by_key(|(_, a)| a.dedicated_vram_mb)
            .map(|(i, _)| i)
            .unwrap_or(0);

        Some(adapters.swap_remove(best_idx))
    }

    /// Persistent Windows PDH query for `\GPU Engine(*)\Utilization Percentage`
    /// using `PdhAddEnglishCounterW` so Turkish (`tr-TR`) and other non-English
    /// Windows locales never fail.
    pub struct PdhGpuMonitor {
        query: isize,
        counter: isize,
    }

    impl PdhGpuMonitor {
        pub fn open() -> Option<Self> {
            unsafe {
                let mut query: isize = 0;
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                    return None;
                }
                let mut counter: isize = 0;
                let status = PdhAddEnglishCounterW(
                    query,
                    w!(r"\GPU Engine(*)\Utilization Percentage"),
                    0,
                    &mut counter,
                );
                if status != 0 || counter == 0 {
                    let _ = PdhCloseQuery(query);
                    return None;
                }
                // Prime first sample (PDH rate counters require 2 samples for a delta).
                let _ = PdhCollectQueryData(query);
                Some(Self { query, counter })
            }
        }

        pub fn collect_samples(&mut self) -> Vec<(String, f64)> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return Vec::new();
                }

                let mut buf_size: u32 = 0;
                let mut item_count: u32 = 0;
                let status = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    None,
                );
                if status != PDH_MORE_DATA || buf_size == 0 {
                    return Vec::new();
                }

                // Allocate u64-aligned storage large enough for PDH_FMT_COUNTERVALUE_ITEM_W array + trailing strings
                let words = (buf_size as usize).div_ceil(std::mem::size_of::<u64>());
                let mut storage = vec![0u64; words];
                let ptr = storage.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;

                let status2 = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    Some(ptr),
                );
                if status2 != 0 || item_count == 0 {
                    return Vec::new();
                }

                let items = std::slice::from_raw_parts(ptr, item_count as usize);
                let mut out = Vec::with_capacity(item_count as usize);
                for item in items {
                    let cstatus = item.FmtValue.CStatus;
                    if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
                        continue;
                    }
                    if item.szName.is_null() {
                        continue;
                    }
                    if let Ok(name) = item.szName.to_string() {
                        let val = item.FmtValue.Anonymous.doubleValue;
                        if val.is_finite() {
                            out.push((name, val));
                        }
                    }
                }
                out
            }
        }
    }

    impl Drop for PdhGpuMonitor {
        fn drop(&mut self) {
            unsafe {
                if self.query != 0 {
                    let _ = PdhCloseQuery(self.query);
                }
            }
        }
    }

    /// Per-PID CPU % tracker using Win32 `GetProcessTimes` (100% locale-independent).
    pub struct PidCpuTracker {
        logical_cores: usize,
        last_pid: Option<u32>,
        last_proc_100ns: u64,
        last_wall: Option<Instant>,
    }

    impl PidCpuTracker {
        pub fn new() -> Self {
            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1);
            Self {
                logical_cores: cores,
                last_pid: None,
                last_proc_100ns: 0,
                last_wall: None,
            }
        }

        fn filetime_to_u64(ft: FILETIME) -> u64 {
            ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
        }

        fn read_process_time_100ns(pid: u32) -> Option<u64> {
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
                let mut creation = FILETIME::default();
                let mut exit = FILETIME::default();
                let mut kernel = FILETIME::default();
                let mut user = FILETIME::default();
                let res = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
                let _ = CloseHandle(handle);
                res.ok()?;
                Some(Self::filetime_to_u64(kernel).saturating_add(Self::filetime_to_u64(user)))
            }
        }

        pub fn sample(&mut self, pid: Option<u32>) -> f64 {
            let Some(pid) = pid else {
                self.last_pid = None;
                self.last_wall = None;
                return 0.0;
            };

            let Some(cur_proc) = Self::read_process_time_100ns(pid) else {
                self.last_pid = None;
                self.last_wall = None;
                return 0.0;
            };
            let now = Instant::now();

            let pct = if self.last_pid == Some(pid) {
                if let Some(prev_wall) = self.last_wall {
                    let delta_wall_100ns = (now.saturating_duration_since(prev_wall).as_nanos() / 100) as u64;
                    let delta_proc_100ns = cur_proc.saturating_sub(self.last_proc_100ns);
                    compute_cpu_percent(delta_proc_100ns, delta_wall_100ns, self.logical_cores)
                } else {
                    0.0
                }
            } else {
                0.0
            };

            self.last_pid = Some(pid);
            self.last_proc_100ns = cur_proc;
            self.last_wall = Some(now);
            pct
        }
    }

    // ---- Dynamic NVML Loader (nvml.dll) ----

    #[repr(C)]
    #[derive(Default)]
    struct NvmlUtilization {
        gpu: u32,
        memory: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct NvmlMemory {
        total: u64,
        free: u64,
        used: u64,
    }

    type NvmlDevice = *mut c_void;
    type FnNvmlInit = unsafe extern "C" fn() -> i32;
    type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
    type FnNvmlDeviceGetCount = unsafe extern "C" fn(*mut u32) -> i32;
    type FnNvmlDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut NvmlDevice) -> i32;
    type FnNvmlDeviceGetName = unsafe extern "C" fn(NvmlDevice, *mut c_char, u32) -> i32;
    type FnNvmlDeviceGetUtilizationRates =
        unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> i32;
    type FnNvmlDeviceGetEncoderUtilization =
        unsafe extern "C" fn(NvmlDevice, *mut u32, *mut u32) -> i32;
    type FnNvmlDeviceGetMemoryInfo = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> i32;
    type FnNvmlDeviceGetTemperature = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> i32;
    type FnNvmlDeviceGetClockInfo = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> i32;
    type FnNvmlDeviceGetCurrentClocksThrottleReasons =
        unsafe extern "C" fn(NvmlDevice, *mut u64) -> i32;

    const NVML_SUCCESS: i32 = 0;
    const NVML_TEMPERATURE_GPU: u32 = 0;
    const NVML_CLOCK_GRAPHICS: u32 = 0;

    #[derive(Debug, Clone)]
    pub struct NvmlSnapshot {
        pub device_name: String,
        pub gpu_util_pct: f64,
        pub enc_util_pct: f64,
        pub vram_used_mb: u64,
        pub vram_total_mb: u64,
        pub temp_c: Option<u32>,
        pub clock_mhz: Option<u32>,
        pub throttle_reasons: u64,
    }

    pub struct DynamicNvml {
        module: HMODULE,
        device: NvmlDevice,
        device_name: String,
        fn_shutdown: FnNvmlShutdown,
        fn_get_util: FnNvmlDeviceGetUtilizationRates,
        fn_get_enc_util: Option<FnNvmlDeviceGetEncoderUtilization>,
        fn_get_mem: FnNvmlDeviceGetMemoryInfo,
        fn_get_temp: Option<FnNvmlDeviceGetTemperature>,
        fn_get_clock: Option<FnNvmlDeviceGetClockInfo>,
        fn_get_throttle: Option<FnNvmlDeviceGetCurrentClocksThrottleReasons>,
    }

    unsafe fn load_sym<T>(module: HMODULE, name: &[u8]) -> Option<T> {
        let proc = GetProcAddress(module, PCSTR(name.as_ptr()))?;
        Some(std::mem::transmute_copy::<_, T>(&proc))
    }

    fn load_nvml_library() -> Option<HMODULE> {
        let candidates = [
            "nvml.dll".to_string(),
            r"C:\Windows\System32\nvml.dll".to_string(),
            r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll".to_string(),
        ];
        for path in candidates {
            let mut wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().collect();
            wide.push(0);
            if let Ok(h) = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
                if !h.is_invalid() {
                    return Some(h);
                }
            }
        }
        None
    }

    impl DynamicNvml {
        pub fn try_init(preferred_name: Option<&str>) -> Option<Self> {
            let module = load_nvml_library()?;
            unsafe {
                let fn_init: FnNvmlInit = load_sym(module, b"nvmlInit_v2\0")?;
                let fn_shutdown: FnNvmlShutdown = load_sym(module, b"nvmlShutdown\0")?;
                let fn_get_count: FnNvmlDeviceGetCount =
                    load_sym(module, b"nvmlDeviceGetCount_v2\0")?;
                let fn_get_handle: FnNvmlDeviceGetHandleByIndex =
                    load_sym(module, b"nvmlDeviceGetHandleByIndex_v2\0")?;
                let fn_get_name: FnNvmlDeviceGetName = load_sym(module, b"nvmlDeviceGetName\0")?;
                let fn_get_util: FnNvmlDeviceGetUtilizationRates =
                    load_sym(module, b"nvmlDeviceGetUtilizationRates\0")?;
                let fn_get_enc_util: Option<FnNvmlDeviceGetEncoderUtilization> =
                    load_sym(module, b"nvmlDeviceGetEncoderUtilization\0");
                let fn_get_mem: FnNvmlDeviceGetMemoryInfo =
                    load_sym(module, b"nvmlDeviceGetMemoryInfo\0")?;
                let fn_get_temp: Option<FnNvmlDeviceGetTemperature> =
                    load_sym(module, b"nvmlDeviceGetTemperature\0");
                let fn_get_clock: Option<FnNvmlDeviceGetClockInfo> =
                    load_sym(module, b"nvmlDeviceGetClockInfo\0");
                let fn_get_throttle: Option<FnNvmlDeviceGetCurrentClocksThrottleReasons> =
                    load_sym(module, b"nvmlDeviceGetCurrentClocksThrottleReasons\0");

                if fn_init() != NVML_SUCCESS {
                    let _ = FreeLibrary(module);
                    return None;
                }

                let mut count: u32 = 0;
                if fn_get_count(&mut count) != NVML_SUCCESS || count == 0 {
                    let _ = fn_shutdown();
                    let _ = FreeLibrary(module);
                    return None;
                }

                let want_lower = preferred_name.map(|s| s.to_ascii_lowercase());
                let mut chosen_device: NvmlDevice = std::ptr::null_mut();
                let mut chosen_name = String::new();

                for idx in 0..count {
                    let mut dev: NvmlDevice = std::ptr::null_mut();
                    if fn_get_handle(idx, &mut dev) != NVML_SUCCESS || dev.is_null() {
                        continue;
                    }
                    let mut buf = [0u8; 128];
                    let name = if fn_get_name(dev, buf.as_mut_ptr() as *mut c_char, buf.len() as u32)
                        == NVML_SUCCESS
                    {
                        CStr::from_ptr(buf.as_ptr() as *const c_char)
                            .to_string_lossy()
                            .trim()
                            .to_string()
                    } else {
                        format!("NVIDIA GPU #{idx}")
                    };

                    if chosen_device.is_null() {
                        chosen_device = dev;
                        chosen_name = name.clone();
                    }
                    if let Some(ref want) = want_lower {
                        let nl = name.to_ascii_lowercase();
                        if nl == *want || nl.contains(want) || want.contains(&nl) {
                            chosen_device = dev;
                            chosen_name = name;
                            break;
                        }
                    }
                }

                if chosen_device.is_null() {
                    let _ = fn_shutdown();
                    let _ = FreeLibrary(module);
                    return None;
                }

                Some(Self {
                    module,
                    device: chosen_device,
                    device_name: chosen_name,
                    fn_shutdown,
                    fn_get_util,
                    fn_get_enc_util,
                    fn_get_mem,
                    fn_get_temp,
                    fn_get_clock,
                    fn_get_throttle,
                })
            }
        }

        pub fn sample(&self) -> Option<NvmlSnapshot> {
            unsafe {
                let mut util = NvmlUtilization::default();
                let gpu_util_pct = if (self.fn_get_util)(self.device, &mut util) == NVML_SUCCESS {
                    (util.gpu as f64).clamp(0.0, 100.0)
                } else {
                    0.0
                };

                let mut enc_util: u32 = 0;
                let mut sampling_us: u32 = 0;
                let enc_util_pct = if let Some(f) = self.fn_get_enc_util {
                    if f(self.device, &mut enc_util, &mut sampling_us) == NVML_SUCCESS {
                        (enc_util as f64).clamp(0.0, 100.0)
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };

                let mut mem = NvmlMemory::default();
                let (vram_used_mb, vram_total_mb) =
                    if (self.fn_get_mem)(self.device, &mut mem) == NVML_SUCCESS {
                        (mem.used / (1024 * 1024), mem.total / (1024 * 1024))
                    } else {
                        (0, 0)
                    };

                let temp_c = self.fn_get_temp.and_then(|f| {
                    let mut t: u32 = 0;
                    if f(self.device, NVML_TEMPERATURE_GPU, &mut t) == NVML_SUCCESS {
                        Some(t)
                    } else {
                        None
                    }
                });

                let clock_mhz = self.fn_get_clock.and_then(|f| {
                    let mut c: u32 = 0;
                    if f(self.device, NVML_CLOCK_GRAPHICS, &mut c) == NVML_SUCCESS {
                        Some(c)
                    } else {
                        None
                    }
                });

                let throttle_reasons = self
                    .fn_get_throttle
                    .and_then(|f| {
                        let mut r: u64 = 0;
                        if f(self.device, &mut r) == NVML_SUCCESS {
                            Some(r)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);

                Some(NvmlSnapshot {
                    device_name: self.device_name.clone(),
                    gpu_util_pct,
                    enc_util_pct,
                    vram_used_mb,
                    vram_total_mb,
                    temp_c,
                    clock_mhz,
                    throttle_reasons,
                })
            }
        }
    }

    impl Drop for DynamicNvml {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.fn_shutdown)();
                let _ = FreeLibrary(self.module);
            }
        }
    }

    /// Stateful hardware sampler owned exclusively by the dedicated telemetry thread
    /// (or invoked synchronously in smoke tests).
    pub struct NativeHardwareSampler {
        dxgi: Option<DxgiAdapterHandle>,
        pdh: Option<PdhGpuMonitor>,
        nvml: Option<DynamicNvml>,
        cpu: PidCpuTracker,
        fallback_detector: CpuFallbackDetector,
        fallback_device_name: String,
        fallback_is_gpu: bool,
    }

    impl NativeHardwareSampler {
        pub fn new(preferred: Option<&VulkanDevice>) -> Self {
            let dxgi = resolve_dxgi_adapter(preferred);
            let preferred_name = preferred
                .map(|d| d.name.as_str())
                .or_else(|| dxgi.as_ref().map(|d| d.name.as_str()));

            // Only initialize NVML when target adapter is NVIDIA (or unknown)
            let target_is_nvidia = preferred_name
                .map(|n| n.to_ascii_lowercase().contains("nvidia"))
                .unwrap_or(true);
            let nvml = if target_is_nvidia {
                DynamicNvml::try_init(preferred_name)
            } else {
                None
            };

            let pdh = PdhGpuMonitor::open();
            let pre_flight_sw = preferred
                .map(|d| d.is_software_rasterizer)
                .unwrap_or_else(|| dxgi.as_ref().map(|d| d.is_software).unwrap_or(true));

            let fallback_device_name = preferred
                .map(|d| d.name.clone())
                .or_else(|| dxgi.as_ref().map(|d| d.name.clone()))
                .or_else(|| nvml.as_ref().map(|n| n.device_name.clone()))
                .unwrap_or_else(|| "CPU".to_string());
            let fallback_is_gpu = !pre_flight_sw && (dxgi.is_some() || nvml.is_some());

            Self {
                dxgi,
                pdh,
                nvml,
                cpu: PidCpuTracker::new(),
                fallback_detector: CpuFallbackDetector::new(pre_flight_sw),
                fallback_device_name,
                fallback_is_gpu,
            }
        }

        pub fn target_luid(&self) -> Option<&str> {
            self.dxgi.as_ref().map(|d| d.luid.as_str())
        }

        pub fn has_nvml(&self) -> bool {
            self.nvml.is_some()
        }

        pub fn has_pdh(&self) -> bool {
            self.pdh.is_some()
        }

        pub fn sample(&mut self, active_pid: Option<u32>, is_paused: bool) -> HardwareTelemetry {
            let pid_cpu_pct = self.cpu.sample(active_pid);

            let pdh_raw = self
                .pdh
                .as_mut()
                .map(|p| p.collect_samples())
                .unwrap_or_default();
            let target_luid = self.dxgi.as_ref().map(|d| d.luid.as_str());

            let pdh_pid = if let Some(pid) = active_pid {
                aggregate_pdh_samples(&pdh_raw, Some(pid), target_luid)
            } else {
                PdhGpuAggregation::default()
            };
            let pdh_sys = aggregate_pdh_samples(&pdh_raw, None, target_luid);

            // 2-Layer CPU-Fallback Detection ALWAYS uses PDH per-PID (never GPU-wide NVML!)
            let cpu_fallback_warning =
                self.fallback_detector
                    .tick(active_pid, is_paused, pdh_pid.pid_gpu_max, pid_cpu_pct);

            let nvml_snap = self.nvml.as_ref().and_then(|n| n.sample());

            let (device_name, vram_used_mb, vram_total_mb, temp_c, clock_mhz, is_throttled, throttle_reason) =
                if let Some(ref nv) = nvml_snap {
                    let under_load = (active_pid.is_some() && !is_paused) || nv.gpu_util_pct >= 15.0;
                    let (throttled, reason) = decode_nvml_throttle(
                        nv.throttle_reasons,
                        nv.clock_mhz.unwrap_or(0),
                        under_load,
                    );
                    (
                        nv.device_name.clone(),
                        nv.vram_used_mb,
                        nv.vram_total_mb,
                        nv.temp_c,
                        nv.clock_mhz,
                        throttled,
                        reason,
                    )
                } else if let Some(ref dx) = self.dxgi {
                    let (used, total) = dx.query_vram_mb();
                    (dx.name.clone(), used, total, None, None, false, None)
                } else {
                    (
                        self.fallback_device_name.clone(),
                        0,
                        0,
                        None,
                        None,
                        false,
                        None,
                    )
                };

            // Combine compute/encode metrics per Phase 0 B.3:
            // - When NVML is available: use NVML GPU % for display (unless CPU fallback triggered,
            //   in which case show per-PID PDH compute % so desktop load doesn't mask CPU fallback),
            //   and combine per-PID PDH VideoEncode with NVML encoder utilization.
            // - On AMD/Intel (no NVML): use LUID-filtered PDH per-PID (active) or system-wide (idle).
            let (compute_pct, encode_pct) = if let Some(ref nv) = nvml_snap {
                let comp = if active_pid.is_some() && cpu_fallback_warning {
                    pdh_pid.compute_pct
                } else {
                    nv.gpu_util_pct
                };
                let enc = if active_pid.is_some() {
                    pdh_pid.encode_pct.max(nv.enc_util_pct)
                } else {
                    nv.enc_util_pct
                };
                (comp, enc)
            } else if active_pid.is_some() {
                (pdh_pid.compute_pct, pdh_pid.encode_pct)
            } else {
                (pdh_sys.compute_pct, pdh_sys.encode_pct)
            };

            HardwareTelemetry {
                device_name,
                is_gpu: self.fallback_is_gpu && !cpu_fallback_warning,
                compute_pct: round1(compute_pct),
                encode_pct: round1(encode_pct),
                cpu_pct: round1(pid_cpu_pct),
                vram_used_mb,
                vram_total_mb,
                temp_c,
                clock_mhz,
                is_throttled,
                throttle_reason,
                cpu_fallback_warning,
                active_pid,
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform_backend {
    use super::*;
    use std::process::Command;

    pub struct NativeHardwareSampler {
        device_name: String,
        is_gpu: bool,
        unified_mem_total_mb: u64,
        logical_cores: usize,
        pre_flight_sw: bool,
    }

    impl NativeHardwareSampler {
        pub fn new(preferred: Option<&VulkanDevice>) -> Self {
            let detected = if preferred.is_none() {
                crate::engine::discovery::detect_macos_gpu_devices()
                    .into_iter()
                    .next()
            } else {
                None
            };
            let chosen = preferred.or(detected.as_ref());
            let pre_flight_sw = chosen.map(|d| d.is_software_rasterizer).unwrap_or(false);
            let device_name = chosen
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "Apple Silicon GPU".to_string());
            let unified_mem_total_mb = crate::engine::discovery::query_macos_memsize_bytes()
                .map(|b| b / (1024 * 1024))
                .unwrap_or(0);
            let logical_cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1);

            Self {
                device_name,
                is_gpu: !pre_flight_sw,
                unified_mem_total_mb,
                logical_cores,
                pre_flight_sw,
            }
        }

        pub fn target_luid(&self) -> Option<&str> {
            None
        }

        pub fn has_nvml(&self) -> bool {
            false
        }

        pub fn has_pdh(&self) -> bool {
            false
        }

        fn sample_pid_ps(&self, pid: u32) -> (f64, u64, bool) {
            let pid_str = pid.to_string();
            let cpu_pct = Command::new("ps")
                .args(["-o", "%cpu=", "-p", &pid_str])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_ps_cpu_percent(&String::from_utf8_lossy(&o.stdout), self.logical_cores))
                .unwrap_or(0.0);

            let rss_mb = Command::new("ps")
                .args(["-o", "rss=", "-p", &pid_str])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_ps_rss_mb(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or(0);

            let is_upscayl = Command::new("ps")
                .args(["-o", "comm=", "-p", &pid_str])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .to_ascii_lowercase()
                        .contains("upscayl")
                })
                .unwrap_or(false);

            (cpu_pct, rss_mb, is_upscayl)
        }

        pub fn sample(&mut self, active_pid: Option<u32>, is_paused: bool) -> HardwareTelemetry {
            let (cpu_pct, rss_mb, is_upscayl) = match active_pid {
                Some(pid) if !is_paused => self.sample_pid_ps(pid),
                _ => (0.0, 0, false),
            };

            // macOS does not expose unprivileged per-process GPU % without root (`powermetrics`),
            // so never emit false CPU-fallback warnings on Apple Silicon Metal/MoltenVK.
            let is_gpu = if is_upscayl {
                true
            } else {
                self.is_gpu
            };

            HardwareTelemetry {
                device_name: self.device_name.clone(),
                is_gpu,
                compute_pct: 0.0,
                encode_pct: 0.0,
                cpu_pct: round1(cpu_pct),
                vram_used_mb: rss_mb,
                vram_total_mb: self.unified_mem_total_mb,
                temp_c: None,
                clock_mhz: None,
                is_throttled: false,
                throttle_reason: None,
                cpu_fallback_warning: self.pre_flight_sw,
                active_pid,
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform_backend {
    use super::*;

    pub struct NativeHardwareSampler {
        device_name: String,
        is_gpu: bool,
        fallback_detector: CpuFallbackDetector,
    }

    impl NativeHardwareSampler {
        pub fn new(preferred: Option<&VulkanDevice>) -> Self {
            let pre_flight_sw = preferred.map(|d| d.is_software_rasterizer).unwrap_or(false);
            Self {
                device_name: preferred
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| "Unknown GPU".to_string()),
                is_gpu: !pre_flight_sw,
                fallback_detector: CpuFallbackDetector::new(pre_flight_sw),
            }
        }

        pub fn target_luid(&self) -> Option<&str> {
            None
        }

        pub fn has_nvml(&self) -> bool {
            false
        }

        pub fn has_pdh(&self) -> bool {
            false
        }

        pub fn sample(&mut self, active_pid: Option<u32>, is_paused: bool) -> HardwareTelemetry {
            let warn = self.fallback_detector.tick(active_pid, is_paused, 0.0, 0.0);
            HardwareTelemetry {
                device_name: self.device_name.clone(),
                is_gpu: self.is_gpu && !warn,
                cpu_fallback_warning: warn,
                active_pid,
                ..Default::default()
            }
        }
    }
}

pub use platform_backend::NativeHardwareSampler;

// ============================================================================
// Background Telemetry Coordinator (`HardwareMonitor`)
// ============================================================================

struct MonitorState {
    active_pid: Option<u32>,
    is_paused: bool,
    latest: HardwareTelemetry,
    initialized: bool,
}

#[derive(Clone)]
pub struct HardwareMonitor {
    state: Arc<(Mutex<MonitorState>, Condvar)>,
}

impl HardwareMonitor {
    pub fn new(preferred_device: Option<&VulkanDevice>) -> Self {
        let initial = HardwareTelemetry {
            device_name: preferred_device
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "Detecting GPU...".to_string()),
            is_gpu: preferred_device
                .map(|d| !d.is_software_rasterizer)
                .unwrap_or(true),
            cpu_fallback_warning: preferred_device
                .map(|d| d.is_software_rasterizer)
                .unwrap_or(false),
            ..Default::default()
        };

        Self {
            state: Arc::new((
                Mutex::new(MonitorState {
                    active_pid: None,
                    is_paused: false,
                    latest: initial,
                    initialized: false,
                }),
                Condvar::new(),
            )),
        }
    }

    /// Update the tracked child process PID & pause flag from `job-progress` events.
    /// Wakes the background monitor thread immediately when a new job starts.
    pub fn set_active_job_state(&self, active_pid: Option<u32>, is_paused: bool) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        let changed = st.active_pid != active_pid || st.is_paused != is_paused;
        st.active_pid = active_pid;
        st.is_paused = is_paused;
        if changed {
            cvar.notify_one();
        }
    }

    /// Return the most recent hardware telemetry snapshot.
    pub fn get_latest(&self) -> HardwareTelemetry {
        let (lock, _) = &*self.state;
        let st = lock.lock().unwrap();
        st.latest.clone()
    }

    /// Spawn the dedicated background telemetry thread:
    /// - 1 Hz while a job process (`active_pid`) is running
    /// - 3 s interval when idle
    /// Emits `hardware-telemetry` Tauri events on every tick.
    pub fn start_background_loop(
        &self,
        app_handle: AppHandle,
        selected_device_index: Option<u32>,
    ) {
        let shared = self.state.clone();
        let _ = std::thread::Builder::new()
            .name("fovea-hw-monitor".to_string())
            .spawn(move || {
                let preferred_device = crate::engine::discovery::probe_engine_status()
                    .ok()
                    .and_then(|status| {
                        let target_idx = selected_device_index.unwrap_or(status.default_device_index);
                        status
                            .devices
                            .into_iter()
                            .find(|d| d.index == target_idx)
                    });

                let mut sampler = NativeHardwareSampler::new(preferred_device.as_ref());

                // Emit an immediate initial snapshot right after priming
                std::thread::sleep(Duration::from_millis(120));

                loop {
                    let (active_pid, is_paused) = {
                        let (lock, _) = &*shared;
                        let st = lock.lock().unwrap();
                        (st.active_pid, st.is_paused)
                    };

                    let snap = sampler.sample(active_pid, is_paused);
                    {
                        let (lock, _) = &*shared;
                        let mut st = lock.lock().unwrap();
                        st.latest = snap.clone();
                        st.initialized = true;
                    }

                    let _ = app_handle.emit("hardware-telemetry", &snap);

                    let sleep_dur = if active_pid.is_some() && !is_paused {
                        Duration::from_secs(1)
                    } else {
                        Duration::from_secs(3)
                    };

                    let (lock, cvar) = &*shared;
                    let st = lock.lock().unwrap();
                    let _ = cvar.wait_timeout(st, sleep_dur);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pdh_gpu_engine_instance_names() {
        let inst = parse_pdh_gpu_instance(
            "pid_23608_luid_0x00000000_0x0000fd02_phys_0_eng_0_engtype_3D",
        )
        .expect("valid 3D instance");
        assert_eq!(inst.pid, 23608);
        assert_eq!(inst.luid, "luid_0x00000000_0x0000fd02");
        assert_eq!(inst.engtype, "3d");

        let enc = parse_pdh_gpu_instance(
            "pid_14980_luid_0x00000000_0x0000fd02_phys_0_eng_6_engtype_VideoEncode",
        )
        .expect("valid VideoEncode instance");
        assert_eq!(enc.pid, 14980);
        assert_eq!(enc.engtype, "videoencode");

        let comp = parse_pdh_gpu_instance(
            "pid_999_luid_0x00000000_0x0000abcd_phys_0_eng_2_engtype_Compute_0",
        )
        .expect("valid Compute_0 instance");
        assert_eq!(comp.pid, 999);
        assert_eq!(comp.engtype, "compute_0");

        assert!(parse_pdh_gpu_instance("_Total").is_none());
        assert!(parse_pdh_gpu_instance("invalid_string").is_none());
    }

    #[test]
    fn aggregates_pdh_samples_filtered_by_pid_and_luid() {
        let target_luid = "luid_0x00000000_0x0000fd02";
        let samples = vec![
            // Real-ESRGAN Vulkan compute reports under engtype_3D!
            (
                "pid_14980_luid_0x00000000_0x0000fd02_phys_0_eng_0_engtype_3D".to_string(),
                64.4,
            ),
            // NVENC reports under engtype_VideoEncode
            (
                "pid_14980_luid_0x00000000_0x0000fd02_phys_0_eng_6_engtype_VideoEncode".to_string(),
                12.8,
            ),
            (
                "pid_14980_luid_0x00000000_0x0000fd02_phys_0_eng_7_engtype_VideoEncode_1".to_string(),
                4.2,
            ),
            (
                "pid_14980_luid_0x00000000_0x0000fd02_phys_0_eng_4_engtype_Copy".to_string(),
                0.3,
            ),
            // Different PID on same GPU (desktop browser) — must be ignored for PID 14980
            (
                "pid_4000_luid_0x00000000_0x0000fd02_phys_0_eng_0_engtype_3D".to_string(),
                31.0,
            ),
            // Same PID on iGPU LUID — must be ignored for target dGPU LUID
            (
                "pid_14980_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_3D".to_string(),
                22.0,
            ),
        ];

        let agg = aggregate_pdh_samples(&samples, Some(14980), Some(target_luid));
        assert!((agg.compute_pct - 64.4).abs() < 0.01);
        assert!((agg.encode_pct - 17.0).abs() < 0.01);
        assert!((agg.pid_gpu_max - 64.4).abs() < 0.01);

        // CPU-only PID sees 0% even though PID 4000 (desktop) uses 31% on same GPU
        let cpu_only = aggregate_pdh_samples(&samples, Some(7777), Some(target_luid));
        assert_eq!(cpu_only.compute_pct, 0.0);
        assert_eq!(cpu_only.pid_gpu_max, 0.0);
    }

    #[test]
    fn cpu_fallback_detector_respects_preflight_warmup_and_5_consecutive_ticks() {
        // Layer 1: pre-flight software rasterizer triggers immediately
        let mut sw = CpuFallbackDetector::new(true);
        assert!(sw.is_warning());
        assert!(sw.tick(Some(100), false, 80.0, 2.0));

        // Layer 2: runtime guard on real GPU
        let mut det = CpuFallbackDetector::new(false);
        assert!(!det.is_warning());

        // 5 warmup ticks with 0% GPU / 73.5% CPU -> still false
        for _ in 0..5 {
            assert!(!det.tick(Some(500), false, 0.0, 73.5));
        }
        // 4 consecutive ticks after warmup -> still false
        for _ in 0..4 {
            assert!(!det.tick(Some(500), false, 0.5, 73.5));
        }
        // 5th consecutive tick -> triggers warning!
        assert!(det.tick(Some(500), false, 0.0, 73.5));
        assert!(det.is_warning());

        // GPU wakes up -> clears runtime warning
        assert!(!det.tick(Some(500), false, 45.0, 5.0));

        // Paused job does not advance fallback counter
        for _ in 0..10 {
            assert!(!det.tick(Some(500), true, 0.0, 80.0));
        }

        // New PID resets warmup & consecutive counters
        for _ in 0..5 {
            assert!(!det.tick(Some(600), false, 0.0, 60.0));
        }
        for _ in 0..4 {
            assert!(!det.tick(Some(600), false, 0.0, 60.0));
        }
        assert!(det.tick(Some(600), false, 0.0, 60.0));
    }

    #[test]
    fn decodes_nvml_sw_power_cap_throttle_below_400mhz() {
        // Phase 0 RTX 3060 exact reading: SwPowerCap (0x4), 210 MHz, under load
        let (throttled, reason) = decode_nvml_throttle(0x4, 210, true);
        assert!(throttled);
        assert_eq!(reason.as_deref(), Some("SwPowerCap"));

        // Normal idle (GpuIdle = 0x1, 210 MHz) is NOT throttled
        let (throttled_idle, reason_idle) = decode_nvml_throttle(0x1, 210, false);
        assert!(!throttled_idle);
        assert!(reason_idle.is_none());

        // High boost clock (1650 MHz) with SwPowerCap is not clamped below 400 MHz
        let (throttled_fast, _) = decode_nvml_throttle(0x4, 1650, true);
        assert!(!throttled_fast);
    }

    #[test]
    fn computes_per_pid_cpu_percent_accurately() {
        // 16 logical cores, 1s wall (10_000_000 100ns), 8 cores saturated (80_000_000 100ns) -> 50%
        let pct = compute_cpu_percent(80_000_000, 10_000_000, 16);
        assert!((pct - 50.0).abs() < 0.01);
        assert_eq!(compute_cpu_percent(100, 0, 16), 0.0);

        // macOS ps %cpu= normalization (250% across 10 cores -> 25%) and rss KB -> MB
        assert!((parse_ps_cpu_percent(" 250.0\n", 10) - 25.0).abs() < 0.01);
        assert_eq!(parse_ps_cpu_percent("", 10), 0.0);
        assert_eq!(parse_ps_rss_mb(" 2097152\n"), 2048);
    }

    #[test]
    fn telemetry_serializes_with_exact_camel_case_contract() {
        let t = HardwareTelemetry {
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
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["deviceName"], "NVIDIA GeForce RTX 3060 Laptop GPU");
        assert_eq!(v["isGpu"], true);
        assert_eq!(v["computePct"], 96.0);
        assert_eq!(v["encodePct"], 38.0);
        assert_eq!(v["cpuPct"], 9.2);
        assert_eq!(v["vramUsedMb"], 2240);
        assert_eq!(v["vramTotalMb"], 6144);
        assert_eq!(v["tempC"], 58);
        assert_eq!(v["clockMhz"], 210);
        assert_eq!(v["isThrottled"], true);
        assert_eq!(v["throttleReason"], "SwPowerCap");
        assert_eq!(v["cpuFallbackWarning"], false);
        assert_eq!(v["activePid"], 12345);
    }

    /// Live hardware smoke test reading real DXGI + PDH + NVML telemetry on this RTX 3060.
    /// Run with: `cargo test live_hardware_telemetry_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_hardware_telemetry_smoke() {
        let status = crate::engine::discovery::probe_engine_status().expect("probe_engine_status");
        let preferred = status
            .devices
            .iter()
            .find(|d| d.index == status.default_device_index);

        let mut sampler = NativeHardwareSampler::new(preferred);
        println!(
            "DXGI LUID={:?}, has_pdh={}, has_nvml={}",
            sampler.target_luid(),
            sampler.has_pdh(),
            sampler.has_nvml()
        );

        std::thread::sleep(Duration::from_millis(250));
        let snap = sampler.sample(Some(std::process::id()), false);
        println!(
            "Live telemetry: {}",
            serde_json::to_string_pretty(&snap).unwrap()
        );

        assert!(snap.is_gpu, "Expected hardware GPU on this machine");
        assert!(
            snap.vram_total_mb > 0,
            "Expected non-zero VRAM total, got {}",
            snap.vram_total_mb
        );
        if sampler.has_nvml() {
            assert!(snap.temp_c.unwrap_or(0) > 0, "Expected non-zero NVML GPU temp");
            assert!(snap.vram_used_mb > 0, "Expected non-zero NVML VRAM used");
        }
    }
}
