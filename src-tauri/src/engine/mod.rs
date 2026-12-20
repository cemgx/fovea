pub mod discovery;
pub mod eta;
pub mod integrity;
pub mod logger;
pub mod models;
pub mod output;
pub mod parser;
pub mod pipeline;
pub mod planner;
pub mod preview;
pub mod probe;
pub mod process;
pub mod queue;
pub mod vfr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Tool not found: {0}")]
    ToolNotFound(String),

    #[error("Media probe failed: {0}")]
    ProbeFailed(String),

    #[error("Invalid plan or configuration: {0}")]
    InvalidPlan(String),

    #[error("Process execution failed: {0}")]
    ProcessFailed(String),

    #[error("Process control failed: {0}")]
    ProcessControl(String),

    #[error("Integrity check failed: {0}")]
    IntegrityFailed(String),

    #[error("Source file changed since job creation: {0}")]
    SourceChanged(String),

    #[error("Job cancelled")]
    Cancelled,

    #[error("Job paused after segment")]
    PausedAfterSegment,

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Insufficient disk space: {0}")]
    InsufficientDiskSpace(String),
}

pub type EngineResult<T> = Result<T, EngineError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Video,
    Image,
}

impl MediaType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Image => "image",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.eq_ignore_ascii_case("image") {
            Self::Image
        } else {
            Self::Video
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetPreset {
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "4k")]
    P4K,
}

impl TargetPreset {
    pub const ALL: [TargetPreset; 4] = [Self::P720, Self::P1080, Self::P1440, Self::P4K];

    pub fn short_edge(&self) -> u32 {
        match self {
            Self::P720 => 720,
            Self::P1080 => 1080,
            Self::P1440 => 1440,
            Self::P4K => 2160,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "1440p",
            Self::P4K => "4k",
        }
    }

    pub fn from_label(s: &str) -> EngineResult<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "720p" | "hd" => Ok(Self::P720),
            "1080p" | "fhd" => Ok(Self::P1080),
            "1440p" | "2k" | "qhd" => Ok(Self::P1440),
            "4k" | "2160p" | "uhd" => Ok(Self::P4K),
            other => Err(EngineError::InvalidPlan(format!(
                "Unknown target resolution preset: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OutputMode {
    BesideSource,
    CustomDir { path: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseMode {
    Instant,
    AfterSegment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PipelineStage {
    Queued,
    Probe,
    Stage,
    Upscale,
    Cooling,
    Finalize,
    Completed,
    Paused,
    Failed,
    Cancelled,
}

impl PipelineStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Probe => "probe",
            Self::Stage => "stage",
            Self::Upscale => "upscale",
            Self::Cooling => "cooling",
            Self::Finalize => "finalize",
            Self::Completed => "completed",
            Self::Paused => "paused",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}
