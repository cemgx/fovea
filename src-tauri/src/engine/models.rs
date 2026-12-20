use crate::engine::process::command_no_window;
use crate::engine::{EngineError, EngineResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAssetUrl {
    pub file_name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionalModelEntry {
    pub id: String,
    pub name: String,
    pub category: String, // "face_restoration" | "upscale"
    pub license: String,
    pub requires_non_commercial_notice: bool,
    pub non_commercial_notice: Option<String>,
    pub description: String,
    pub approx_size_mb: u32,
    pub installed: bool,
    pub install_path: Option<String>,
    pub assets: Vec<ModelAssetUrl>,
}

/// Optional user-downloaded models directory (`app_data_dir/models/optional`).
/// NonCommercial models are NEVER bundled in the repository and only live here after explicit user opt-in.
pub fn optional_models_dir() -> PathBuf {
    crate::db::Database::default_app_data_dir()
        .join("models")
        .join("optional")
}

fn catalog_templates() -> Vec<OptionalModelEntry> {
    vec![
        OptionalModelEntry {
            id: "gfpgan-v1.4".to_string(),
            name: "GFPGAN v1.4".to_string(),
            category: "face_restoration".to_string(),
            license: "Apache-2.0".to_string(),
            requires_non_commercial_notice: false,
            non_commercial_notice: None,
            description: "Blind face restoration weights for portrait enhancement and archival photos.".to_string(),
            approx_size_mb: 332,
            installed: false,
            install_path: None,
            assets: vec![ModelAssetUrl {
                file_name: "GFPGANv1.4.pth".to_string(),
                url: "https://github.com/TencentARC/GFPGAN/releases/download/v1.3.4/GFPGANv1.4.pth".to_string(),
            }],
        },
        OptionalModelEntry {
            id: "4x-ultrasharp".to_string(),
            name: "4x-UltraSharp".to_string(),
            category: "upscale".to_string(),
            license: "CC BY-NC-SA 4.0".to_string(),
            requires_non_commercial_notice: true,
            non_commercial_notice: Some(
                "4x-UltraSharp is licensed under CC BY-NC-SA 4.0 (NonCommercial ShareAlike). It is not bundled with Fovea and may only be downloaded and used for non-commercial purposes.".to_string(),
            ),
            description: "High-sharpness 4x ncnn photo upscale model for crisp textures and architecture.".to_string(),
            approx_size_mb: 34,
            installed: false,
            install_path: None,
            assets: vec![
                ModelAssetUrl {
                    file_name: "4x-ultrasharp.param".to_string(),
                    url: "https://raw.githubusercontent.com/upscayl/custom-models/main/models/ultrasharp-4x.param".to_string(),
                },
                ModelAssetUrl {
                    file_name: "4x-ultrasharp.bin".to_string(),
                    url: "https://raw.githubusercontent.com/upscayl/custom-models/main/models/ultrasharp-4x.bin".to_string(),
                },
            ],
        },
        OptionalModelEntry {
            id: "4x-remacri".to_string(),
            name: "4x-Remacri".to_string(),
            category: "upscale".to_string(),
            license: "CC BY-NC-SA 4.0".to_string(),
            requires_non_commercial_notice: true,
            non_commercial_notice: Some(
                "4x-Remacri is licensed under CC BY-NC-SA 4.0 (NonCommercial ShareAlike). It is not bundled with Fovea and may only be downloaded and used for non-commercial purposes.".to_string(),
            ),
            description: "Natural-texture 4x ncnn photo model tuned to preserve film grain and organic detail.".to_string(),
            approx_size_mb: 34,
            installed: false,
            install_path: None,
            assets: vec![
                ModelAssetUrl {
                    file_name: "4x-remacri.param".to_string(),
                    url: "https://raw.githubusercontent.com/upscayl/custom-models/main/models/remacri-4x.param".to_string(),
                },
                ModelAssetUrl {
                    file_name: "4x-remacri.bin".to_string(),
                    url: "https://raw.githubusercontent.com/upscayl/custom-models/main/models/remacri-4x.bin".to_string(),
                },
            ],
        },
    ]
}

fn check_installed(dir: &Path, entry: &OptionalModelEntry) -> (bool, Option<String>) {
    if entry.assets.is_empty() {
        return (false, None);
    }
    let all_present = entry
        .assets
        .iter()
        .all(|a| dir.join(&a.file_name).is_file());
    if all_present {
        let primary = dir.join(&entry.assets[0].file_name);
        (true, Some(primary.to_string_lossy().into_owned()))
    } else {
        (false, None)
    }
}

/// List all optional models with their live installation status in `dir`.
pub fn get_optional_models_in(dir: &Path) -> Vec<OptionalModelEntry> {
    catalog_templates()
        .into_iter()
        .map(|mut entry| {
            let (installed, install_path) = check_installed(dir, &entry);
            entry.installed = installed;
            entry.install_path = install_path;
            entry
        })
        .collect()
}

/// List all optional models using the default `%APPDATA%\app.fovea.desktop\models\optional` directory.
pub fn get_optional_models() -> Vec<OptionalModelEntry> {
    get_optional_models_in(&optional_models_dir())
}

/// Resolve the directory containing `<model_id>.param` and `<model_id>.bin`,
/// checking the primary bundled `models_dir` first and then the optional user-installed directory.
pub fn resolve_ncnn_models_dir(primary_dir: &Path, model_id: &str) -> PathBuf {
    let has_pair = |dir: &Path| {
        dir.join(format!("{model_id}.param")).is_file()
            && dir.join(format!("{model_id}.bin")).is_file()
    };

    if has_pair(primary_dir) {
        return primary_dir.to_path_buf();
    }

    let opt_dir = optional_models_dir();
    if has_pair(&opt_dir) {
        return opt_dir;
    }

    primary_dir.to_path_buf()
}

/// Download an optional model into `target_dir`, enforcing NonCommercial license confirmation.
pub fn download_optional_model_to(
    target_dir: &Path,
    model_id: &str,
    accepted_license: bool,
) -> EngineResult<OptionalModelEntry> {
    let mut entry = catalog_templates()
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(model_id))
        .ok_or_else(|| EngineError::NotFound(format!("Unknown optional model: {model_id}")))?;

    if entry.requires_non_commercial_notice && !accepted_license {
        return Err(EngineError::InvalidPlan(format!(
            "Explicit NonCommercial license confirmation is required before downloading {} ({})",
            entry.name, entry.license
        )));
    }

    std::fs::create_dir_all(target_dir)?;

    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };

    for asset in &entry.assets {
        let final_path = target_dir.join(&asset.file_name);
        if final_path.is_file()
            && std::fs::metadata(&final_path)
                .map(|m| m.len() > 256)
                .unwrap_or(false)
        {
            continue;
        }

        let tmp_path = target_dir.join(format!("{}.tmp", asset.file_name));
        let _ = std::fs::remove_file(&tmp_path);

        let out = command_no_window(curl_bin)
            .args(["-fsSL", "--retry", "2", "--connect-timeout", "15", "-o"])
            .arg(&tmp_path)
            .arg(&asset.url)
            .output()?;

        if !out.status.success() || !tmp_path.is_file() {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(EngineError::ProcessFailed(format!(
                "Failed to download {}: {}",
                asset.file_name,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }

        let downloaded_len = std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0);
        if downloaded_len < 256 {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(EngineError::ProcessFailed(format!(
                "Downloaded asset {} appears invalid ({} bytes)",
                asset.file_name, downloaded_len
            )));
        }

        if final_path.exists() {
            let _ = std::fs::remove_file(&final_path);
        }
        std::fs::rename(&tmp_path, &final_path)?;
    }

    let (installed, install_path) = check_installed(target_dir, &entry);
    entry.installed = installed;
    entry.install_path = install_path;
    Ok(entry)
}

pub fn download_optional_model(
    model_id: &str,
    accepted_license: bool,
) -> EngineResult<OptionalModelEntry> {
    download_optional_model_to(&optional_models_dir(), model_id, accepted_license)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn lists_three_optional_models_with_exact_license_metadata() {
        let dir = tempdir().unwrap();
        let list = get_optional_models_in(dir.path());
        assert_eq!(list.len(), 3);

        let gfpgan = list.iter().find(|m| m.id == "gfpgan-v1.4").unwrap();
        assert_eq!(gfpgan.license, "Apache-2.0");
        assert!(!gfpgan.requires_non_commercial_notice);
        assert!(!gfpgan.installed);

        let ultrasharp = list.iter().find(|m| m.id == "4x-ultrasharp").unwrap();
        assert_eq!(ultrasharp.license, "CC BY-NC-SA 4.0");
        assert!(ultrasharp.requires_non_commercial_notice);
        assert!(ultrasharp.non_commercial_notice.is_some());

        let remacri = list.iter().find(|m| m.id == "4x-remacri").unwrap();
        assert_eq!(remacri.license, "CC BY-NC-SA 4.0");
        assert!(remacri.requires_non_commercial_notice);
    }

    #[test]
    fn rejects_non_commercial_download_without_explicit_confirmation() {
        let dir = tempdir().unwrap();
        let err = download_optional_model_to(dir.path(), "4x-ultrasharp", false).unwrap_err();
        assert!(err.to_string().contains("NonCommercial"));

        let err2 = download_optional_model_to(dir.path(), "4x-remacri", false).unwrap_err();
        assert!(err2.to_string().contains("NonCommercial"));
    }

    #[test]
    fn detects_installed_optional_ncnn_pair() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("4x-ultrasharp.param"), b"param").unwrap();
        std::fs::write(dir.path().join("4x-ultrasharp.bin"), b"bin").unwrap();

        let list = get_optional_models_in(dir.path());
        let ultrasharp = list.iter().find(|m| m.id == "4x-ultrasharp").unwrap();
        assert!(ultrasharp.installed);
        assert!(ultrasharp.install_path.is_some());
    }
}
