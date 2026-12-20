use crate::engine::{EngineError, EngineResult, JobStatus, MediaType, OutputMode};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub status: JobStatus,
    pub media_type: MediaType,
    pub input_path: String,
    pub output_path: String,
    pub target_preset: String,
    pub target_width: u32,
    pub target_height: u32,
    pub model: String,
    pub processor: String,
    pub scale_factor: u32,
    pub model_native_scale: u32,
    pub needs_downscale: bool,
    pub device_index: u32,
    pub gpu_name: String,
    pub codec: String,
    pub quality_cq: u32,
    pub src_width: u32,
    pub src_height: u32,
    pub src_frames: u64,
    pub src_duration_secs: f64,
    pub src_fps: f64,
    pub src_rotation: i32,
    pub src_audio_streams: usize,
    pub src_subtitle_streams: usize,
    pub src_is_vfr: bool,
    pub src_has_b_frames: i32,
    pub src_is_open_gop: bool,
    pub src_blake3: Option<String>,
    pub src_file_size: u64,
    pub src_mtime_ns: i64,
    pub src_audio_hash: Option<String>,
    pub src_sub_hash: Option<String>,
    pub src_pts_json: Option<String>,
    pub total_segments: usize,
    pub completed_segments: usize,
    pub progress: f64,
    pub stage: String,
    pub work_dir: Option<String>,
    pub output_blake3: Option<String>,
    pub output_file_size: Option<u64>,
    pub error_message: Option<String>,
    pub queue_order: i64,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
    pub elapsed_secs: f64,
    pub thumbnail_path: Option<String>,
    #[serde(default)]
    pub interpolate_fps: Option<u32>,
    #[serde(default)]
    pub denoise_level: Option<String>,
    #[serde(default)]
    pub quiet_mode: bool,
    #[serde(default)]
    pub max_temp_c: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSegmentRecord {
    pub job_id: String,
    pub seg_index: usize,
    pub start_pts: f64,
    pub end_pts: Option<f64>,
    pub expected_frames: u64,
    pub actual_frames: u64,
    pub output_path: String,
    pub blake3: Option<String>,
    pub duration_secs: f64,
    pub status: String, // "pending" | "committed"
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedStatRecord {
    pub model: String,
    pub scale: u32,
    pub gpu_name: String,
    pub ms_per_megapixel: f64,
    pub sample_count: u64,
    pub updated_at: String,
}

fn default_max_temp_c() -> Option<u32> {
    Some(80)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub output_mode: OutputMode,
    pub default_video_model: String,
    pub default_photo_model: String,
    pub default_target: String,
    pub selected_device_index: Option<u32>,
    pub segment_duration_secs: u32,
    pub codec_preference: String,
    pub quality_cq: u32,
    pub prevent_sleep: bool,
    #[serde(default)]
    pub quiet_mode: bool,
    #[serde(default = "default_max_temp_c")]
    pub max_temp_c: Option<u32>,
    pub language: Option<String>,
    pub theme: Option<String>,
    pub palette: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            output_mode: OutputMode::BesideSource,
            default_video_model: "realesr-animevideov3".to_string(),
            default_photo_model: "realesrgan-x4plus".to_string(),
            default_target: "1440p".to_string(),
            selected_device_index: None,
            segment_duration_secs: 15,
            codec_preference: "auto".to_string(),
            quality_cq: 20,
            prevent_sleep: true,
            quiet_mode: false,
            max_temp_c: Some(80),
            language: None,
            theme: None,
            palette: None,
        }
    }
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open_at(path: &Path) -> EngineResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> EngineResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn default_app_data_dir() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("app.fovea.desktop");
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("app.fovea.desktop");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
                return PathBuf::from(xdg).join("app.fovea.desktop");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("app.fovea.desktop");
            }
        }
        std::env::temp_dir().join("app.fovea.desktop")
    }

    pub fn default_db_path() -> PathBuf {
        Self::default_app_data_dir().join("fovea.db")
    }

    fn init_schema(&self) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                media_type TEXT NOT NULL,
                input_path TEXT NOT NULL,
                output_path TEXT NOT NULL,
                target_preset TEXT NOT NULL,
                target_width INTEGER NOT NULL,
                target_height INTEGER NOT NULL,
                model TEXT NOT NULL,
                processor TEXT NOT NULL,
                scale_factor INTEGER NOT NULL,
                model_native_scale INTEGER NOT NULL DEFAULT 4,
                needs_downscale INTEGER NOT NULL DEFAULT 0,
                device_index INTEGER NOT NULL DEFAULT 0,
                gpu_name TEXT NOT NULL DEFAULT '',
                codec TEXT NOT NULL DEFAULT 'hevc_nvenc',
                quality_cq INTEGER NOT NULL DEFAULT 20,
                src_width INTEGER NOT NULL,
                src_height INTEGER NOT NULL,
                src_frames INTEGER NOT NULL DEFAULT 1,
                src_duration_secs REAL NOT NULL DEFAULT 0.0,
                src_fps REAL NOT NULL DEFAULT 30.0,
                src_rotation INTEGER NOT NULL DEFAULT 0,
                src_audio_streams INTEGER NOT NULL DEFAULT 0,
                src_subtitle_streams INTEGER NOT NULL DEFAULT 0,
                src_is_vfr INTEGER NOT NULL DEFAULT 0,
                src_has_b_frames INTEGER NOT NULL DEFAULT 0,
                src_is_open_gop INTEGER NOT NULL DEFAULT 0,
                src_blake3 TEXT,
                src_file_size INTEGER NOT NULL DEFAULT 0,
                src_mtime_ns INTEGER NOT NULL DEFAULT 0,
                src_audio_hash TEXT,
                src_sub_hash TEXT,
                src_pts_json TEXT,
                total_segments INTEGER NOT NULL DEFAULT 0,
                completed_segments INTEGER NOT NULL DEFAULT 0,
                progress REAL NOT NULL DEFAULT 0.0,
                stage TEXT NOT NULL DEFAULT 'queued',
                work_dir TEXT,
                output_blake3 TEXT,
                output_file_size INTEGER,
                error_message TEXT,
                queue_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                completed_at TEXT,
                elapsed_secs REAL NOT NULL DEFAULT 0.0,
                thumbnail_path TEXT,
                interpolate_fps INTEGER,
                denoise_level TEXT,
                quiet_mode INTEGER NOT NULL DEFAULT 0,
                max_temp_c INTEGER
            );

            CREATE TABLE IF NOT EXISTS job_segments (
                job_id TEXT NOT NULL,
                seg_index INTEGER NOT NULL,
                start_pts REAL NOT NULL,
                end_pts REAL,
                expected_frames INTEGER NOT NULL,
                actual_frames INTEGER NOT NULL DEFAULT 0,
                output_path TEXT NOT NULL,
                blake3 TEXT,
                duration_secs REAL NOT NULL DEFAULT 0.0,
                status TEXT NOT NULL DEFAULT 'pending',
                updated_at TEXT NOT NULL,
                PRIMARY KEY (job_id, seg_index),
                FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS speed_stats (
                model TEXT NOT NULL,
                scale INTEGER NOT NULL,
                gpu_name TEXT NOT NULL,
                ms_per_megapixel REAL NOT NULL,
                sample_count INTEGER NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (model, scale, gpu_name)
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_jobs_status_order ON jobs(status, queue_order);
            CREATE INDEX IF NOT EXISTS idx_jobs_completed_at ON jobs(completed_at DESC);
            ",
        )?;

        // Idempotent schema migrations for Phase 5 columns on existing databases
        for ddl in [
            "ALTER TABLE jobs ADD COLUMN interpolate_fps INTEGER",
            "ALTER TABLE jobs ADD COLUMN denoise_level TEXT",
            "ALTER TABLE jobs ADD COLUMN quiet_mode INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE jobs ADD COLUMN max_temp_c INTEGER",
        ] {
            let _ = conn.execute(ddl, []);
        }
        Ok(())
    }

    pub fn insert_job(&self, job: &JobRecord) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO jobs (
                id, status, media_type, input_path, output_path,
                target_preset, target_width, target_height, model, processor,
                scale_factor, model_native_scale, needs_downscale, device_index, gpu_name,
                codec, quality_cq, src_width, src_height, src_frames,
                src_duration_secs, src_fps, src_rotation, src_audio_streams, src_subtitle_streams,
                src_is_vfr, src_has_b_frames, src_is_open_gop, src_blake3, src_file_size,
                src_mtime_ns, src_audio_hash, src_sub_hash, src_pts_json, total_segments,
                completed_segments, progress, stage, work_dir, output_blake3,
                output_file_size, error_message, queue_order, created_at, updated_at,
                completed_at, elapsed_secs, thumbnail_path, interpolate_fps, denoise_level,
                quiet_mode, max_temp_c
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20,
                ?21, ?22, ?23, ?24, ?25,
                ?26, ?27, ?28, ?29, ?30,
                ?31, ?32, ?33, ?34, ?35,
                ?36, ?37, ?38, ?39, ?40,
                ?41, ?42, ?43, ?44, ?45,
                ?46, ?47, ?48, ?49, ?50,
                ?51, ?52
            )",
            params![
                job.id,
                job.status.as_str(),
                job.media_type.as_str(),
                job.input_path,
                job.output_path,
                job.target_preset,
                job.target_width,
                job.target_height,
                job.model,
                job.processor,
                job.scale_factor,
                job.model_native_scale,
                job.needs_downscale as i32,
                job.device_index,
                job.gpu_name,
                job.codec,
                job.quality_cq,
                job.src_width,
                job.src_height,
                job.src_frames as i64,
                job.src_duration_secs,
                job.src_fps,
                job.src_rotation,
                job.src_audio_streams as i64,
                job.src_subtitle_streams as i64,
                job.src_is_vfr as i32,
                job.src_has_b_frames,
                job.src_is_open_gop as i32,
                job.src_blake3,
                job.src_file_size as i64,
                job.src_mtime_ns,
                job.src_audio_hash,
                job.src_sub_hash,
                job.src_pts_json,
                job.total_segments as i64,
                job.completed_segments as i64,
                job.progress,
                job.stage,
                job.work_dir,
                job.output_blake3,
                job.output_file_size.map(|v| v as i64),
                job.error_message,
                job.queue_order,
                job.created_at,
                job.updated_at,
                job.completed_at,
                job.elapsed_secs,
                job.thumbnail_path,
                job.interpolate_fps.map(|v| v as i64),
                job.denoise_level,
                job.quiet_mode as i32,
                job.max_temp_c.map(|v| v as i64),
            ],
        )?;
        Ok(())
    }

    fn row_to_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobRecord> {
        Ok(JobRecord {
            id: row.get(0)?,
            status: JobStatus::from_str_lossy(&row.get::<_, String>(1)?),
            media_type: MediaType::from_str_lossy(&row.get::<_, String>(2)?),
            input_path: row.get(3)?,
            output_path: row.get(4)?,
            target_preset: row.get(5)?,
            target_width: row.get(6)?,
            target_height: row.get(7)?,
            model: row.get(8)?,
            processor: row.get(9)?,
            scale_factor: row.get(10)?,
            model_native_scale: row.get(11)?,
            needs_downscale: row.get::<_, i32>(12)? != 0,
            device_index: row.get(13)?,
            gpu_name: row.get(14)?,
            codec: row.get(15)?,
            quality_cq: row.get(16)?,
            src_width: row.get(17)?,
            src_height: row.get(18)?,
            src_frames: row.get::<_, i64>(19)?.max(0) as u64,
            src_duration_secs: row.get(20)?,
            src_fps: row.get(21)?,
            src_rotation: row.get(22)?,
            src_audio_streams: row.get::<_, i64>(23)?.max(0) as usize,
            src_subtitle_streams: row.get::<_, i64>(24)?.max(0) as usize,
            src_is_vfr: row.get::<_, i32>(25)? != 0,
            src_has_b_frames: row.get(26)?,
            src_is_open_gop: row.get::<_, i32>(27)? != 0,
            src_blake3: row.get(28)?,
            src_file_size: row.get::<_, i64>(29)?.max(0) as u64,
            src_mtime_ns: row.get(30)?,
            src_audio_hash: row.get(31)?,
            src_sub_hash: row.get(32)?,
            src_pts_json: row.get(33)?,
            total_segments: row.get::<_, i64>(34)?.max(0) as usize,
            completed_segments: row.get::<_, i64>(35)?.max(0) as usize,
            progress: row.get(36)?,
            stage: row.get(37)?,
            work_dir: row.get(38)?,
            output_blake3: row.get(39)?,
            output_file_size: row.get::<_, Option<i64>>(40)?.map(|v| v.max(0) as u64),
            error_message: row.get(41)?,
            queue_order: row.get(42)?,
            created_at: row.get(43)?,
            updated_at: row.get(44)?,
            completed_at: row.get(45)?,
            elapsed_secs: row.get(46)?,
            thumbnail_path: row.get(47)?,
            interpolate_fps: row.get::<_, Option<i64>>(48)?.map(|v| v.max(0) as u32),
            denoise_level: row.get(49)?,
            quiet_mode: row.get::<_, i32>(50).unwrap_or(0) != 0,
            max_temp_c: row.get::<_, Option<i64>>(51)?.map(|v| v.max(0) as u32),
        })
    }

    const JOB_SELECT: &'static str = "
        SELECT
            id, status, media_type, input_path, output_path,
            target_preset, target_width, target_height, model, processor,
            scale_factor, model_native_scale, needs_downscale, device_index, gpu_name,
            codec, quality_cq, src_width, src_height, src_frames,
            src_duration_secs, src_fps, src_rotation, src_audio_streams, src_subtitle_streams,
            src_is_vfr, src_has_b_frames, src_is_open_gop, src_blake3, src_file_size,
            src_mtime_ns, src_audio_hash, src_sub_hash, src_pts_json, total_segments,
            completed_segments, progress, stage, work_dir, output_blake3,
            output_file_size, error_message, queue_order, created_at, updated_at,
            completed_at, elapsed_secs, thumbnail_path, interpolate_fps, denoise_level,
            quiet_mode, max_temp_c
        FROM jobs
    ";

    pub fn get_job(&self, job_id: &str) -> EngineResult<Option<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("{} WHERE id = ?1", Self::JOB_SELECT);
        let res = conn
            .query_row(&sql, params![job_id], Self::row_to_job)
            .optional()?;
        Ok(res)
    }

    pub fn list_active_and_queued_jobs(&self) -> EngineResult<Vec<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "{} WHERE status IN ('queued', 'running', 'paused') ORDER BY queue_order ASC, created_at ASC",
            Self::JOB_SELECT
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], Self::row_to_job)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_all_jobs(&self) -> EngineResult<Vec<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "{} ORDER BY queue_order ASC, created_at DESC",
            Self::JOB_SELECT
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], Self::row_to_job)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_resumable_jobs(&self) -> EngineResult<Vec<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "{} WHERE status IN ('paused', 'running') OR (status = 'failed' AND completed_segments > 0 AND work_dir IS NOT NULL) ORDER BY updated_at DESC",
            Self::JOB_SELECT
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], Self::row_to_job)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_history(&self) -> EngineResult<Vec<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "{} WHERE status IN ('completed', 'failed', 'cancelled') ORDER BY COALESCE(completed_at, updated_at) DESC",
            Self::JOB_SELECT
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], Self::row_to_job)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn next_queue_order(&self) -> EngineResult<i64> {
        let conn = self.conn.lock().unwrap();
        let max_order: Option<i64> =
            conn.query_row("SELECT MAX(queue_order) FROM jobs", [], |r| r.get(0))?;
        Ok(max_order.unwrap_or(0) + 1)
    }

    pub fn next_queued_job(&self) -> EngineResult<Option<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "{} WHERE status = 'queued' ORDER BY queue_order ASC, created_at ASC LIMIT 1",
            Self::JOB_SELECT
        );
        let res = conn.query_row(&sql, [], Self::row_to_job).optional()?;
        Ok(res)
    }

    pub fn update_job_status(
        &self,
        job_id: &str,
        status: JobStatus,
        stage: &str,
        error_message: Option<&str>,
    ) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE jobs SET status = ?1, stage = ?2, error_message = ?3, updated_at = ?4 WHERE id = ?5",
            params![status.as_str(), stage, error_message, now, job_id],
        )?;
        Ok(())
    }

    pub fn update_job_progress(
        &self,
        job_id: &str,
        progress: f64,
        stage: &str,
        completed_segments: usize,
        total_segments: usize,
        elapsed_secs: f64,
    ) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE jobs SET progress = ?1, stage = ?2, completed_segments = ?3, total_segments = ?4, elapsed_secs = ?5, updated_at = ?6 WHERE id = ?7",
            params![
                progress,
                stage,
                completed_segments as i64,
                total_segments as i64,
                elapsed_secs,
                now,
                job_id
            ],
        )?;
        Ok(())
    }

    pub fn update_job_source_metadata(
        &self,
        job_id: &str,
        src_blake3: &str,
        src_file_size: u64,
        src_mtime_ns: i64,
        src_audio_hash: &str,
        src_sub_hash: &str,
        work_dir: &str,
        total_segments: usize,
    ) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE jobs SET src_blake3 = ?1, src_file_size = ?2, src_mtime_ns = ?3, src_audio_hash = ?4, src_sub_hash = ?5, work_dir = ?6, total_segments = ?7, updated_at = ?8 WHERE id = ?9",
            params![
                src_blake3,
                src_file_size as i64,
                src_mtime_ns,
                src_audio_hash,
                src_sub_hash,
                work_dir,
                total_segments as i64,
                now,
                job_id
            ],
        )?;
        Ok(())
    }

    pub fn mark_job_completed(
        &self,
        job_id: &str,
        output_blake3: &str,
        output_file_size: u64,
        elapsed_secs: f64,
    ) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE jobs SET status = 'completed', stage = 'completed', progress = 100.0, output_blake3 = ?1, output_file_size = ?2, elapsed_secs = ?3, completed_at = ?4, updated_at = ?4, error_message = NULL WHERE id = ?5",
            params![output_blake3, output_file_size as i64, elapsed_secs, now, job_id],
        )?;
        Ok(())
    }

    /// On startup, any job left in `'running'` state from an unclean crash becomes `'paused'`
    /// so it surfaces cleanly in `list_resumable_jobs` for user resume.
    pub fn recover_interrupted_jobs(&self) -> EngineResult<usize> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        let count = conn.execute(
            "UPDATE jobs SET status = 'paused', stage = 'paused', updated_at = ?1 WHERE status = 'running'",
            params![now],
        )?;
        Ok(count)
    }

    pub fn reorder_jobs(&self, ordered_ids: &[String]) -> EngineResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let now = Utc::now().to_rfc3339();
        for (idx, id) in ordered_ids.iter().enumerate() {
            tx.execute(
                "UPDATE jobs SET queue_order = ?1, updated_at = ?2 WHERE id = ?3",
                params![(idx as i64) + 1, now, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_job(&self, job_id: &str) -> EngineResult<bool> {
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute("DELETE FROM jobs WHERE id = ?1", params![job_id])?;
        Ok(affected > 0)
    }

    // ---- Job Segments Journal ----

    pub fn upsert_segment(&self, seg: &JobSegmentRecord) -> EngineResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO job_segments (
                job_id, seg_index, start_pts, end_pts, expected_frames,
                actual_frames, output_path, blake3, duration_secs, status, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(job_id, seg_index) DO UPDATE SET
                start_pts = excluded.start_pts,
                end_pts = excluded.end_pts,
                expected_frames = excluded.expected_frames,
                actual_frames = excluded.actual_frames,
                output_path = excluded.output_path,
                blake3 = excluded.blake3,
                duration_secs = excluded.duration_secs,
                status = excluded.status,
                updated_at = excluded.updated_at",
            params![
                seg.job_id,
                seg.seg_index as i64,
                seg.start_pts,
                seg.end_pts,
                seg.expected_frames as i64,
                seg.actual_frames as i64,
                seg.output_path,
                seg.blake3,
                seg.duration_secs,
                seg.status,
                seg.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_segments(&self, job_id: &str) -> EngineResult<Vec<JobSegmentRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT job_id, seg_index, start_pts, end_pts, expected_frames,
                    actual_frames, output_path, blake3, duration_secs, status, updated_at
             FROM job_segments WHERE job_id = ?1 ORDER BY seg_index ASC",
        )?;
        let rows = stmt
            .query_map(params![job_id], |row| {
                Ok(JobSegmentRecord {
                    job_id: row.get(0)?,
                    seg_index: row.get::<_, i64>(1)?.max(0) as usize,
                    start_pts: row.get(2)?,
                    end_pts: row.get(3)?,
                    expected_frames: row.get::<_, i64>(4)?.max(0) as u64,
                    actual_frames: row.get::<_, i64>(5)?.max(0) as u64,
                    output_path: row.get(6)?,
                    blake3: row.get(7)?,
                    duration_secs: row.get(8)?,
                    status: row.get(9)?,
                    updated_at: row.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---- Speed Stats ----

    pub fn get_speed_stat(
        &self,
        model: &str,
        scale: u32,
        gpu_name: &str,
    ) -> EngineResult<Option<SpeedStatRecord>> {
        let conn = self.conn.lock().unwrap();
        let res = conn
            .query_row(
                "SELECT model, scale, gpu_name, ms_per_megapixel, sample_count, updated_at
                 FROM speed_stats WHERE model = ?1 AND scale = ?2 AND gpu_name = ?3",
                params![model, scale, gpu_name],
                |row| {
                    Ok(SpeedStatRecord {
                        model: row.get(0)?,
                        scale: row.get(1)?,
                        gpu_name: row.get(2)?,
                        ms_per_megapixel: row.get(3)?,
                        sample_count: row.get::<_, i64>(4)?.max(0) as u64,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(res)
    }

    pub fn record_speed_stat(
        &self,
        model: &str,
        scale: u32,
        gpu_name: &str,
        measured_ms_per_mp: f64,
    ) -> EngineResult<()> {
        if !measured_ms_per_mp.is_finite() || measured_ms_per_mp <= 0.0 {
            return Ok(());
        }
        let existing = self.get_speed_stat(model, scale, gpu_name)?;
        let (next_val, next_count) = match existing {
            Some(prev) => {
                let alpha = 0.25;
                let blended = alpha * measured_ms_per_mp + (1.0 - alpha) * prev.ms_per_megapixel;
                (blended, prev.sample_count + 1)
            }
            None => (measured_ms_per_mp, 1),
        };
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO speed_stats (model, scale, gpu_name, ms_per_megapixel, sample_count, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(model, scale, gpu_name) DO UPDATE SET
                 ms_per_megapixel = excluded.ms_per_megapixel,
                 sample_count = excluded.sample_count,
                 updated_at = excluded.updated_at",
            params![model, scale, gpu_name, next_val, next_count as i64, now],
        )?;
        Ok(())
    }

    // ---- Settings ----

    pub fn get_settings(&self) -> EngineResult<AppSettings> {
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> EngineResult<()> {
        let json = serde_json::to_string(settings)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }
}

pub fn ensure_job_exists(db: &Database, job_id: &str) -> EngineResult<JobRecord> {
    db.get_job(job_id)?
        .ok_or_else(|| EngineError::NotFound(format!("Job '{job_id}' not found")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_job(id: &str, status: JobStatus) -> JobRecord {
        let now = Utc::now().to_rfc3339();
        JobRecord {
            id: id.to_string(),
            status,
            media_type: MediaType::Video,
            input_path: r"C:\tmp\in.mp4".to_string(),
            output_path: r"C:\tmp\in_1440p.mp4".to_string(),
            target_preset: "1440p".to_string(),
            target_width: 2560,
            target_height: 1440,
            model: "realesr-animevideov3".to_string(),
            processor: "realesrgan".to_string(),
            scale_factor: 2,
            model_native_scale: 2,
            needs_downscale: false,
            device_index: 0,
            gpu_name: "RTX 3060".to_string(),
            codec: "hevc_nvenc".to_string(),
            quality_cq: 20,
            src_width: 1280,
            src_height: 720,
            src_frames: 300,
            src_duration_secs: 10.0,
            src_fps: 30.0,
            src_rotation: 0,
            src_audio_streams: 1,
            src_subtitle_streams: 0,
            src_is_vfr: false,
            src_has_b_frames: 0,
            src_is_open_gop: false,
            src_blake3: Some("abc".to_string()),
            src_file_size: 1024,
            src_mtime_ns: 12345,
            src_audio_hash: Some("hash".to_string()),
            src_sub_hash: Some(String::new()),
            src_pts_json: None,
            total_segments: 2,
            completed_segments: 0,
            progress: 0.0,
            stage: "queued".to_string(),
            work_dir: Some(r"C:\tmp\work".to_string()),
            output_blake3: None,
            output_file_size: None,
            error_message: None,
            queue_order: 1,
            created_at: now.clone(),
            updated_at: now,
            completed_at: None,
            elapsed_secs: 0.0,
            thumbnail_path: None,
            interpolate_fps: None,
            denoise_level: None,
            quiet_mode: false,
            max_temp_c: Some(80),
        }
    }

    #[test]
    fn sqlite_jobs_segments_speed_stats_and_settings_crud() {
        let db = Database::open_in_memory().unwrap();

        let job = sample_job("job-1", JobStatus::Running);
        db.insert_job(&job).unwrap();

        let seg = JobSegmentRecord {
            job_id: "job-1".to_string(),
            seg_index: 0,
            start_pts: 0.0,
            end_pts: Some(5.0),
            expected_frames: 150,
            actual_frames: 150,
            output_path: r"C:\tmp\seg_0000.mp4".to_string(),
            blake3: Some("deadbeef".to_string()),
            duration_secs: 5.0,
            status: "committed".to_string(),
            updated_at: Utc::now().to_rfc3339(),
        };
        db.upsert_segment(&seg).unwrap();
        let segs = db.list_segments("job-1").unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].blake3.as_deref(), Some("deadbeef"));

        // Crash recovery turns running -> paused
        assert_eq!(db.recover_interrupted_jobs().unwrap(), 1);
        let resumable = db.list_resumable_jobs().unwrap();
        assert_eq!(resumable.len(), 1);
        assert_eq!(resumable[0].status, JobStatus::Paused);

        // Complete job -> moves to history
        db.mark_job_completed("job-1", "finalhash64", 4096, 12.5)
            .unwrap();
        let history = db.list_history().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].output_blake3.as_deref(), Some("finalhash64"));

        // Speed stats EWMA update
        db.record_speed_stat("realesr-animevideov3", 2, "RTX 3060", 1000.0)
            .unwrap();
        db.record_speed_stat("realesr-animevideov3", 2, "RTX 3060", 1400.0)
            .unwrap();
        let stat = db
            .get_speed_stat("realesr-animevideov3", 2, "RTX 3060")
            .unwrap()
            .unwrap();
        assert_eq!(stat.sample_count, 2);
        assert!((stat.ms_per_megapixel - 1100.0).abs() < 1e-6);

        // Settings roundtrip
        let mut settings = db.get_settings().unwrap();
        settings.quality_cq = 18;
        settings.output_mode = OutputMode::CustomDir {
            path: r"D:\Exports".to_string(),
        };
        db.save_settings(&settings).unwrap();
        let loaded = db.get_settings().unwrap();
        assert_eq!(loaded.quality_cq, 18);
        assert_eq!(loaded.output_mode, settings.output_mode);

        // Deleting job cascades to job_segments
        assert!(db.delete_job("job-1").unwrap());
        assert!(db.list_segments("job-1").unwrap().is_empty());
    }
}
