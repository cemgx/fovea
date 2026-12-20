use crate::engine::process::command_no_window;
use crate::engine::EngineResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPaths {
    pub video2x: Option<PathBuf>,
    pub upscayl_bin: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub models_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VulkanDevice {
    pub index: u32,
    pub name: String,
    pub device_type: String,
    pub vulkan_version: String,
    pub driver_version: String,
    pub device_id: String,
    pub is_discrete: bool,
    pub is_software_rasterizer: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub processor: String,
    pub supported_scales: Vec<u32>,
    pub media_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStatus {
    pub tools: ToolPaths,
    pub video2x_version: Option<String>,
    pub ffmpeg_version: Option<String>,
    pub devices: Vec<VulkanDevice>,
    pub default_device_index: u32,
    pub available_encoders: Vec<String>,
    pub preferred_encoder: String,
    pub video_models: Vec<ModelInfo>,
    pub photo_models: Vec<ModelInfo>,
    pub video_ready: bool,
    pub photo_ready: bool,
    pub warnings: Vec<String>,
}

fn sw_rasterizer_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(llvmpipe|lavapipe|swiftshader|microsoft basic render|warp|software)")
            .expect("valid software rasterizer regex")
    })
}

fn find_exe_in_candidates(name: &str, extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    // 1. Exe-adjacent sidecars/ (and macOS .app bundle Contents/Resources/sidecars/)
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            let mut sidecar_roots = vec![exe_dir.join("sidecars")];
            if let Some(contents_dir) = exe_dir.parent() {
                sidecar_roots.push(contents_dir.join("Resources").join("sidecars"));
            }
            for root in &sidecar_roots {
                let sidecar_dirs = [
                    root.clone(),
                    root.join(name),
                    root.join("video2x"),
                    root.join("upscayl-bin"),
                    root.join("ffmpeg"),
                ];
                for dir in &sidecar_dirs {
                    let candidate = dir.join(&exe_name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    // 2. Explicit standard install paths (e.g. C:\Tools\... on Windows, ~/Tools & Homebrew on macOS)
    for dir in extra_dirs {
        let candidate = dir.join(&exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    // 3. System PATH
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

#[cfg(target_os = "macos")]
fn macos_extra_tool_dirs(sub: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home_tools = PathBuf::from(home).join("Tools");
        dirs.push(home_tools.join(sub));
        dirs.push(home_tools);
    }
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs
}

fn find_models_dir() -> Option<PathBuf> {
    // 1. Exe-adjacent sidecars/models (and macOS .app Contents/Resources/sidecars/models)
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            let candidate = exe_dir.join("sidecars").join("models");
            if candidate.is_dir() {
                return Some(candidate);
            }
            if let Some(contents_dir) = exe_dir.parent() {
                let mac_res = contents_dir
                    .join("Resources")
                    .join("sidecars")
                    .join("models");
                if mac_res.is_dir() {
                    return Some(mac_res);
                }
            }
        }
    }

    // 2. Standard platform install paths
    #[cfg(windows)]
    {
        let standard = PathBuf::from(r"C:\Tools\models");
        if standard.is_dir() {
            return Some(standard);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home_models = PathBuf::from(home).join("Tools").join("models");
            if home_models.is_dir() {
                return Some(home_models);
            }
        }
        for brew_dir in ["/opt/homebrew/share/fovea/models", "/usr/local/share/fovea/models"] {
            let p = PathBuf::from(brew_dir);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home_models = PathBuf::from(home).join("Tools").join("models");
            if home_models.is_dir() {
                return Some(home_models);
            }
        }
    }

    // 3. Sibling `models` directory next to upscayl-bin
    #[cfg(windows)]
    let upscayl_extras = vec![PathBuf::from(r"C:\Tools\upscayl-bin")];
    #[cfg(target_os = "macos")]
    let upscayl_extras = macos_extra_tool_dirs("upscayl-bin");
    #[cfg(not(any(windows, target_os = "macos")))]
    let upscayl_extras: Vec<PathBuf> = Vec::new();

    if let Some(upscayl) = find_exe_in_candidates("upscayl-bin", &upscayl_extras) {
        if let Some(parent) = upscayl.parent() {
            let sibling = parent.join("models");
            if sibling.is_dir() {
                return Some(sibling);
            }
        }
    }

    None
}

pub fn discover_tools() -> ToolPaths {
    #[cfg(windows)]
    let (v2x_dirs, up_dirs, ff_dirs) = (
        vec![PathBuf::from(r"C:\Tools\video2x")],
        vec![PathBuf::from(r"C:\Tools\upscayl-bin")],
        vec![
            PathBuf::from(r"C:\ffmpeg\bin"),
            PathBuf::from(r"C:\Tools\ffmpeg"),
        ],
    );

    #[cfg(target_os = "macos")]
    let (v2x_dirs, up_dirs, ff_dirs) = (
        macos_extra_tool_dirs("video2x"),
        macos_extra_tool_dirs("upscayl-bin"),
        macos_extra_tool_dirs("ffmpeg"),
    );

    #[cfg(not(any(windows, target_os = "macos")))]
    let (v2x_dirs, up_dirs, ff_dirs): (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) =
        (Vec::new(), Vec::new(), Vec::new());

    let video2x = find_exe_in_candidates("video2x", &v2x_dirs);
    let upscayl_bin = find_exe_in_candidates("upscayl-bin", &up_dirs);
    let ffmpeg = find_exe_in_candidates("ffmpeg", &ff_dirs);
    let ffprobe = find_exe_in_candidates("ffprobe", &ff_dirs);
    let models_dir = find_models_dir();

    ToolPaths {
        video2x,
        upscayl_bin,
        ffmpeg,
        ffprobe,
        models_dir,
    }
}

/// Parse `system_profiler SPDisplaysDataType -json` output into `VulkanDevice` entries
/// for macOS Apple Silicon (Metal / MoltenVK) and discrete GPUs.
pub fn parse_macos_system_profiler_gpus(
    json_stdout: &str,
    memsize_bytes: Option<u64>,
) -> Vec<VulkanDevice> {
    let parsed: serde_json::Value = match serde_json::from_str(json_stdout) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let Some(entries) = parsed.get("SPDisplaysDataType").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let unified_gb = memsize_bytes
        .filter(|&b| b > 0)
        .map(|b| ((b as f64) / 1_073_741_824.0).round() as u64);

    let mut devices = Vec::new();
    for (idx, item) in entries.iter().enumerate() {
        let name = item
            .get("sppci_model")
            .or_else(|| item.get("_name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Apple GPU")
            .to_string();

        let vendor = item
            .get("spdisplays_vendor")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let bus = item
            .get("sppci_bus")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let is_apple_silicon = name.to_ascii_lowercase().contains("apple")
            || vendor.to_ascii_lowercase().contains("apple")
            || bus.to_ascii_lowercase().contains("builtin");

        let cores_str = item
            .get("sppci_cores")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.trim().to_string())
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty());

        let metal_raw = item
            .get("spdisplays_mtlgpufamilysupport")
            .or_else(|| item.get("spdisplays_metal"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let metal_lower = metal_raw.to_ascii_lowercase();
        let vulkan_version = if metal_lower.contains("metal4") {
            "Metal 4 (MoltenVK)".to_string()
        } else if metal_lower.contains("metal3") {
            "Metal 3 (MoltenVK)".to_string()
        } else if metal_lower.contains("metal2") {
            "Metal 2 (MoltenVK)".to_string()
        } else {
            "Metal (MoltenVK)".to_string()
        };

        let mut driver_parts = Vec::new();
        if let Some(cores) = cores_str {
            driver_parts.push(format!("{cores}-core GPU"));
        }
        if is_apple_silicon {
            if let Some(gb) = unified_gb {
                driver_parts.push(format!("{gb} GB Unified"));
            }
        }
        let driver_version = if driver_parts.is_empty() {
            "Apple Metal".to_string()
        } else {
            driver_parts.join(" · ")
        };

        let device_type = if is_apple_silicon {
            "Unified Metal GPU".to_string()
        } else {
            "Discrete Metal GPU".to_string()
        };

        let device_id = item
            .get("spdisplays_device-id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if is_apple_silicon {
                    "apple-silicon".to_string()
                } else {
                    format!("metal-{idx}")
                }
            });

        let is_sw = sw_rasterizer_regex().is_match(&name);

        devices.push(VulkanDevice {
            index: idx as u32,
            name,
            device_type,
            vulkan_version,
            driver_version,
            device_id,
            is_discrete: !is_sw,
            is_software_rasterizer: is_sw,
        });
    }

    devices
}

#[cfg(target_os = "macos")]
pub fn query_macos_memsize_bytes() -> Option<u64> {
    std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
}

#[cfg(target_os = "macos")]
pub fn detect_macos_gpu_devices() -> Vec<VulkanDevice> {
    let memsize = query_macos_memsize_bytes();
    if let Ok(out) = std::process::Command::new("system_profiler")
        .args(["SPDisplaysDataType", "-json"])
        .output()
    {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let parsed = parse_macos_system_profiler_gpus(&stdout, memsize);
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }

    let brand = std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Apple Silicon GPU".to_string());

    let driver_version = memsize
        .map(|b| format!("{} GB Unified", ((b as f64) / 1_073_741_824.0).round() as u64))
        .unwrap_or_else(|| "Apple Metal".to_string());

    vec![VulkanDevice {
        index: 0,
        name: brand,
        device_type: "Unified Metal GPU".to_string(),
        vulkan_version: "Metal (MoltenVK)".to_string(),
        driver_version,
        device_id: "apple-silicon".to_string(),
        is_discrete: true,
        is_software_rasterizer: false,
    }]
}

/// Parse `video2x --list-devices` output into structured `VulkanDevice` entries.
pub fn parse_video2x_devices(stdout: &str) -> Vec<VulkanDevice> {
    let header_re = Regex::new(r"^\s*(\d+)\.\s+(.+?)\s*$").expect("valid device header regex");
    let mut devices = Vec::new();
    let mut current: Option<VulkanDevice> = None;

    for raw_line in stdout.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(caps) = header_re.captures(line) {
            if let Some(dev) = current.take() {
                devices.push(dev);
            }
            let index = caps[1].parse::<u32>().unwrap_or(0);
            let name = caps[2].trim().to_string();
            let name_is_sw = sw_rasterizer_regex().is_match(&name);
            current = Some(VulkanDevice {
                index,
                name,
                device_type: String::new(),
                vulkan_version: String::new(),
                driver_version: String::new(),
                device_id: String::new(),
                is_discrete: false,
                is_software_rasterizer: name_is_sw,
            });
            continue;
        }

        if let Some(dev) = current.as_mut() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("Type:") {
                let dtype = val.trim().to_string();
                let dtype_lower = dtype.to_ascii_lowercase();
                dev.is_discrete = dtype_lower.contains("discrete");
                if dtype_lower.contains("cpu") || dtype_lower.contains("virtual") {
                    dev.is_software_rasterizer = true;
                }
                dev.device_type = dtype;
            } else if let Some(val) = trimmed.strip_prefix("Vulkan API Version:") {
                dev.vulkan_version = val.trim().to_string();
            } else if let Some(val) = trimmed.strip_prefix("Driver Version:") {
                dev.driver_version = val.trim().to_string();
            } else if let Some(val) = trimmed.strip_prefix("Device ID:") {
                dev.device_id = val.trim().to_string();
            }
        }
    }

    if let Some(dev) = current.take() {
        devices.push(dev);
    }

    devices
}

/// Choose the default Vulkan device index: first non-software Discrete GPU,
/// else first non-software GPU, else 0.
pub fn select_default_device(devices: &[VulkanDevice]) -> u32 {
    if let Some(d) = devices
        .iter()
        .find(|d| d.is_discrete && !d.is_software_rasterizer)
    {
        return d.index;
    }
    if let Some(d) = devices.iter().find(|d| !d.is_software_rasterizer) {
        return d.index;
    }
    devices.first().map(|d| d.index).unwrap_or(0)
}

/// Parse `ffmpeg -hide_banner -encoders` output for supported hardware & fallback video encoders.
pub fn parse_ffmpeg_encoders(stdout: &str) -> Vec<String> {
    const CANDIDATES: &[&str] = &[
        "hevc_nvenc",
        "h264_nvenc",
        "hevc_videotoolbox",
        "h264_videotoolbox",
        "hevc_amf",
        "h264_amf",
        "hevc_qsv",
        "h264_qsv",
        "libx265",
        "libx264",
    ];
    let mut found = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        // Format: ` V..... hevc_nvenc           NVIDIA NVENC hevc encoder ...`
        let mut parts = trimmed.split_whitespace();
        let flags = match parts.next() {
            Some(f) if f.starts_with('V') => f,
            _ => continue,
        };
        let _ = flags;
        if let Some(enc_name) = parts.next() {
            if CANDIDATES.contains(&enc_name) && !found.iter().any(|e| e == enc_name) {
                found.push(enc_name.to_string());
            }
        }
    }
    // Sort in priority order
    found.sort_by_key(|e| {
        CANDIDATES
            .iter()
            .position(|c| *c == e.as_str())
            .unwrap_or(usize::MAX)
    });
    found
}

/// Pick the best available video encoder matching GPU vendor + fallback order.
pub fn pick_preferred_encoder(available: &[String], devices: &[VulkanDevice], device_idx: u32) -> String {
    let selected = devices.iter().find(|d| d.index == device_idx);
    let name_lower = selected
        .map(|d| d.name.to_ascii_lowercase())
        .unwrap_or_default();

    let preferred_order: &[&str] = if name_lower.contains("apple") || cfg!(target_os = "macos") {
        &["hevc_videotoolbox", "h264_videotoolbox", "libx265", "libx264"]
    } else if name_lower.contains("nvidia") {
        &["hevc_nvenc", "h264_nvenc", "libx265", "libx264"]
    } else if name_lower.contains("amd") || name_lower.contains("radeon") {
        &["hevc_amf", "h264_amf", "libx265", "libx264"]
    } else if name_lower.contains("intel") {
        &["hevc_qsv", "h264_qsv", "libx265", "libx264"]
    } else {
        &[
            "hevc_nvenc",
            "hevc_videotoolbox",
            "hevc_amf",
            "hevc_qsv",
            "h264_nvenc",
            "h264_videotoolbox",
            "h264_amf",
            "h264_qsv",
            "libx265",
            "libx264",
        ]
    };

    for enc in preferred_order {
        if available.iter().any(|a| a == enc) {
            return (*enc).to_string();
        }
    }
    "libx264".to_string()
}

pub fn builtin_video_models() -> Vec<ModelInfo> {
    #[cfg(target_os = "macos")]
    {
        return vec![
            ModelInfo {
                id: "realesr-animevideov3".to_string(),
                label: "Real-ESRGAN Fast Video (v3)".to_string(),
                processor: "upscayl-bin".to_string(),
                supported_scales: vec![2, 3, 4],
                media_type: "video".to_string(),
            },
            ModelInfo {
                id: "realesrgan-plus".to_string(),
                label: "Real-ESRGAN Plus (4x High Detail)".to_string(),
                processor: "upscayl-bin".to_string(),
                supported_scales: vec![4],
                media_type: "video".to_string(),
            },
            ModelInfo {
                id: "realesrgan-plus-anime".to_string(),
                label: "Real-ESRGAN Plus Anime (4x)".to_string(),
                processor: "upscayl-bin".to_string(),
                supported_scales: vec![4],
                media_type: "video".to_string(),
            },
        ];
    }

    #[cfg(not(target_os = "macos"))]
    vec![
        ModelInfo {
            id: "realesr-animevideov3".to_string(),
            label: "Real-ESRGAN Fast Video (v3)".to_string(),
            processor: "realesrgan".to_string(),
            supported_scales: vec![2, 3, 4],
            media_type: "video".to_string(),
        },
        ModelInfo {
            id: "realesrgan-plus".to_string(),
            label: "Real-ESRGAN Plus (4x High Detail)".to_string(),
            processor: "realesrgan".to_string(),
            supported_scales: vec![4],
            media_type: "video".to_string(),
        },
        ModelInfo {
            id: "realesrgan-plus-anime".to_string(),
            label: "Real-ESRGAN Plus Anime (4x)".to_string(),
            processor: "realesrgan".to_string(),
            supported_scales: vec![4],
            media_type: "video".to_string(),
        },
        ModelInfo {
            id: "realcugan-se".to_string(),
            label: "Real-CUGAN SE (Animation)".to_string(),
            processor: "realcugan".to_string(),
            supported_scales: vec![2, 3, 4],
            media_type: "video".to_string(),
        },
        ModelInfo {
            id: "realcugan-pro".to_string(),
            label: "Real-CUGAN Pro (Animation)".to_string(),
            processor: "realcugan".to_string(),
            supported_scales: vec![2, 3],
            media_type: "video".to_string(),
        },
    ]
}

pub fn discover_photo_models(models_dir: Option<&Path>) -> Vec<ModelInfo> {
    let mut models = Vec::new();
    let Some(dir) = models_dir else {
        return models;
    };

    let known = [
        ("realesrgan-x4plus", "Real-ESRGAN x4 Plus (Photo)", vec![2, 3, 4]),
        (
            "realesrgan-x4plus-anime",
            "Real-ESRGAN x4 Plus Anime",
            vec![2, 3, 4],
        ),
        (
            "realesr-animevideov3-x2",
            "Real-ESRGAN Fast v3 (2x)",
            vec![2],
        ),
        (
            "realesr-animevideov3-x3",
            "Real-ESRGAN Fast v3 (3x)",
            vec![3],
        ),
        (
            "realesr-animevideov3-x4",
            "Real-ESRGAN Fast v3 (4x)",
            vec![4],
        ),
    ];

    for (id, label, scales) in known {
        let param = dir.join(format!("{id}.param"));
        let bin = dir.join(format!("{id}.bin"));
        if param.is_file() && bin.is_file() {
            models.push(ModelInfo {
                id: id.to_string(),
                label: label.to_string(),
                processor: "upscayl-bin".to_string(),
                supported_scales: scales,
                media_type: "image".to_string(),
            });
        }
    }

    // Also pick up any additional custom BSD/permissive ncnn model pairs in models_dir
    scan_extra_ncnn_models(dir, &mut models);

    // Also include user-installed optional ncnn models (e.g. 4x-ultrasharp, 4x-remacri)
    let opt_dir = crate::engine::models::optional_models_dir();
    if opt_dir.is_dir() && opt_dir != dir {
        scan_extra_ncnn_models(&opt_dir, &mut models);
    }

    models
}

fn scan_extra_ncnn_models(dir: &Path, models: &mut Vec<ModelInfo>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut stems: Vec<String> = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("param") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if dir.join(format!("{stem}.bin")).is_file() {
                        stems.push(stem.to_string());
                    }
                }
            }
        }
        stems.sort();
        for stem in stems {
            if !models.iter().any(|m| m.id == stem) {
                let label = match stem.as_str() {
                    "4x-ultrasharp" => "4x-UltraSharp (Optional)".to_string(),
                    "4x-remacri" => "4x-Remacri (Optional)".to_string(),
                    other => other.to_string(),
                };
                models.push(ModelInfo {
                    id: stem,
                    label,
                    processor: "upscayl-bin".to_string(),
                    supported_scales: vec![2, 3, 4],
                    media_type: "image".to_string(),
                });
            }
        }
    }
}

pub fn probe_engine_status() -> EngineResult<EngineStatus> {
    let tools = discover_tools();
    let mut warnings = Vec::new();

    #[cfg(not(target_os = "macos"))]
    let (video2x_version, devices) = {
        let mut v2x_ver = None;
        let mut devs = Vec::new();
        if let Some(v2x) = &tools.video2x {
            if let Ok(out) = command_no_window(v2x).arg("--version").output() {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !text.is_empty() {
                    v2x_ver = Some(text);
                }
            }
            // CRITICAL: Video2X 6.4.0 uses `--list-devices` (NOT `--list-gpus`)
            if let Ok(out) = command_no_window(v2x).arg("--list-devices").output() {
                let stdout = String::from_utf8_lossy(&out.stdout);
                devs = parse_video2x_devices(&stdout);
            }
        } else {
            warnings.push(
                "video2x.exe not found in sidecars/, C:\\Tools\\video2x, or PATH".to_string(),
            );
        }
        (v2x_ver, devs)
    };

    #[cfg(target_os = "macos")]
    let (mut video2x_version, devices) = {
        // macOS uses the native upscayl-bin (Metal/MoltenVK) + FFmpeg VideoToolbox segmented pipeline
        let devs = detect_macos_gpu_devices();
        let ver = if tools.upscayl_bin.is_some() {
            Some("upscayl-bin (Metal) + VideoToolbox".to_string())
        } else {
            None
        };
        (ver, devs)
    };

    let default_device_index = select_default_device(&devices);
    if devices.is_empty() {
        #[cfg(target_os = "macos")]
        warnings.push("No Metal/Vulkan GPU devices detected via system_profiler".to_string());
        #[cfg(not(target_os = "macos"))]
        warnings.push("No Vulkan GPU devices detected via video2x --list-devices".to_string());
    } else if let Some(dev) = devices.iter().find(|d| d.index == default_device_index) {
        if dev.is_software_rasterizer {
            warnings.push(format!(
                "Selected GPU device '{}' appears to be a CPU software rasterizer",
                dev.name
            ));
        } else if !dev.is_discrete {
            warnings.push(format!(
                "No discrete GPU detected; defaulting to integrated GPU '{}'",
                dev.name
            ));
        }
    }

    let mut ffmpeg_version = None;
    let mut available_encoders = Vec::new();

    if let Some(ffmpeg) = &tools.ffmpeg {
        if let Ok(out) = command_no_window(ffmpeg).arg("-version").output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(first) = stdout.lines().next() {
                ffmpeg_version = Some(first.trim().to_string());
            }
        }
        if let Ok(out) = command_no_window(ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            available_encoders = parse_ffmpeg_encoders(&stdout);
        }
    } else if cfg!(target_os = "macos") {
        warnings.push("ffmpeg not found in sidecars/, /opt/homebrew/bin, or PATH (run `brew install ffmpeg`)".to_string());
    } else {
        warnings.push("ffmpeg.exe not found in sidecars/ or PATH".to_string());
    }

    if tools.ffprobe.is_none() {
        if cfg!(target_os = "macos") {
            warnings.push("ffprobe not found in sidecars/, /opt/homebrew/bin, or PATH".to_string());
        } else {
            warnings.push("ffprobe.exe not found in sidecars/ or PATH".to_string());
        }
    }
    if tools.upscayl_bin.is_none() {
        if cfg!(target_os = "macos") {
            warnings.push("upscayl-bin not found in sidecars/, ~/Tools/upscayl-bin, or PATH".to_string());
        } else {
            warnings.push("upscayl-bin.exe not found in sidecars/, C:\\Tools\\upscayl-bin, or PATH".to_string());
        }
    }
    if tools.models_dir.is_none() {
        if cfg!(target_os = "macos") {
            warnings.push("AI models directory not found in sidecars/models or ~/Tools/models".to_string());
        } else {
            warnings.push("Photo models directory not found in sidecars/models or C:\\Tools\\models".to_string());
        }
    }

    let preferred_encoder = pick_preferred_encoder(&available_encoders, &devices, default_device_index);
    let video_models = builtin_video_models();
    let photo_models = discover_photo_models(tools.models_dir.as_deref());

    let photo_ready = tools.upscayl_bin.is_some()
        && tools.models_dir.is_some()
        && tools.ffmpeg.is_some()
        && tools.ffprobe.is_some()
        && !photo_models.is_empty();

    #[cfg(target_os = "macos")]
    let video_ready = {
        let ready = photo_ready;
        if ready && !available_encoders.iter().any(|e| e.contains("videotoolbox")) {
            video2x_version = Some(format!("upscayl-bin (Metal) + {preferred_encoder}"));
        }
        ready
    };

    #[cfg(not(target_os = "macos"))]
    let video_ready = tools.video2x.is_some() && tools.ffmpeg.is_some() && tools.ffprobe.is_some();

    Ok(EngineStatus {
        tools,
        video2x_version,
        ffmpeg_version,
        devices,
        default_device_index,
        available_encoders,
        preferred_encoder,
        video_models,
        photo_models,
        video_ready,
        photo_ready,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_video2x_list_devices_and_prefers_discrete_gpu() {
        let sample = "\
0. Intel(R) UHD Graphics\r\n\
\tType: Integrated GPU\r\n\
\tVulkan API Version: 1.3.215\r\n\
\tDriver Version: 0.404.2121\r\n\
\tDevice ID: 0x9bc4\r\n\
1. NVIDIA GeForce RTX 3060 Laptop GPU\r\n\
\tType: Discrete GPU\r\n\
\tVulkan API Version: 1.4.341\r\n\
\tDriver Version: 610.352.0\r\n\
\tDevice ID: 0x2520\r\n\
2. llvmpipe (LLVM 17.0.6, 256 bits)\r\n\
\tType: CPU\r\n\
\tVulkan API Version: 1.3.274\r\n\
\tDriver Version: 0.0.1\r\n\
\tDevice ID: 0x0000\r\n";

        let devices = parse_video2x_devices(sample);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].index, 0);
        assert!(!devices[0].is_discrete);
        assert!(!devices[0].is_software_rasterizer);

        assert_eq!(devices[1].index, 1);
        assert_eq!(devices[1].name, "NVIDIA GeForce RTX 3060 Laptop GPU");
        assert!(devices[1].is_discrete);
        assert!(!devices[1].is_software_rasterizer);
        assert_eq!(devices[1].device_id, "0x2520");

        assert!(devices[2].is_software_rasterizer);
        assert_eq!(select_default_device(&devices), 1);
    }

    #[test]
    fn detects_microsoft_basic_render_as_software_rasterizer() {
        let sample = "0. Microsoft Basic Render Driver\n\tType: Virtual GPU\n";
        let devices = parse_video2x_devices(sample);
        assert_eq!(devices.len(), 1);
        assert!(devices[0].is_software_rasterizer);
    }

    #[test]
    fn parses_ffmpeg_encoders_in_priority_order() {
        let sample = "\
Encoders:
 V..... libx264              libx264 H.264 / AVC
 V..... h264_nvenc           NVIDIA NVENC H.264 encoder
 V..... hevc_nvenc           NVIDIA NVENC hevc encoder
 V..... libx265              libx265 H.265 / HEVC
 A..... aac                  AAC (Advanced Audio Coding)
";
        let encoders = parse_ffmpeg_encoders(sample);
        assert_eq!(encoders, vec!["hevc_nvenc", "h264_nvenc", "libx265", "libx264"]);
    }

    #[test]
    fn parses_macos_system_profiler_apple_silicon_gpu_and_prefers_videotoolbox() {
        let sample = r#"{
            "SPDisplaysDataType": [
                {
                    "_name": "Apple M4",
                    "sppci_model": "Apple M4",
                    "spdisplays_vendor": "sppci_vendor_Apple",
                    "sppci_cores": "10",
                    "spdisplays_mtlgpufamilysupport": "spdisplays_metal3",
                    "sppci_bus": "spdisplays_builtin",
                    "sppci_device_type": "spdisplays_gpu"
                }
            ]
        }"#;
        let mem_16gb = 16u64 * 1024 * 1024 * 1024;
        let devices = parse_macos_system_profiler_gpus(sample, Some(mem_16gb));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].index, 0);
        assert_eq!(devices[0].name, "Apple M4");
        assert_eq!(devices[0].device_type, "Unified Metal GPU");
        assert_eq!(devices[0].vulkan_version, "Metal 3 (MoltenVK)");
        assert!(devices[0].driver_version.contains("10-core GPU"));
        assert!(devices[0].driver_version.contains("16 GB Unified"));
        assert!(devices[0].is_discrete);
        assert!(!devices[0].is_software_rasterizer);
        assert_eq!(select_default_device(&devices), 0);

        let ffmpeg_enc_sample = "\
Encoders:
 V..... libx264              libx264 H.264 / AVC
 V..... h264_videotoolbox    VideoToolbox H.264 Encoder
 V..... hevc_videotoolbox    VideoToolbox H.265 Encoder
 V..... libx265              libx265 H.265 / HEVC
";
        let encoders = parse_ffmpeg_encoders(ffmpeg_enc_sample);
        assert_eq!(
            encoders,
            vec!["hevc_videotoolbox", "h264_videotoolbox", "libx265", "libx264"]
        );
        assert_eq!(
            pick_preferred_encoder(&encoders, &devices, 0),
            "hevc_videotoolbox"
        );
    }
}
