import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  isPermissionGranted,
  requestPermission,
  sendNotification
} from '@tauri-apps/plugin-notification';

// ============================================================================
// Exact Rust Serde Types (Phase 2: snake_case | Phase 3: camelCase)
// ============================================================================

export type MediaType = 'video' | 'image';
export type TargetPreset = '720p' | '1080p' | '1440p' | '4k';
export type PauseMode = 'instant' | 'after_segment';
export type JobStatus = 'queued' | 'running' | 'paused' | 'completed' | 'failed' | 'cancelled';
export type PipelineStage =
  | 'queued'
  | 'probe'
  | 'stage'
  | 'upscale'
  | 'cooling'
  | 'finalize'
  | 'completed'
  | 'paused'
  | 'failed'
  | 'cancelled';
export type EtaState = 'calculating' | 'estimated' | 'paused' | 'completed';

export type OutputMode =
  | { mode: 'beside_source' }
  | { mode: 'custom_dir'; path: string };

export interface ToolPaths {
  video2x: string | null;
  upscayl_bin: string | null;
  ffmpeg: string | null;
  ffprobe: string | null;
  models_dir: string | null;
}

export interface VulkanDevice {
  index: number;
  name: string;
  device_type: string;
  vulkan_version: string;
  driver_version: string;
  device_id: string;
  is_discrete: boolean;
  is_software_rasterizer: boolean;
}

export interface ModelInfo {
  id: string;
  label: string;
  processor: string;
  supported_scales: number[];
  media_type: string;
}

export interface EngineStatus {
  tools: ToolPaths;
  video2x_version: string | null;
  ffmpeg_version: string | null;
  devices: VulkanDevice[];
  default_device_index: number;
  available_encoders: string[];
  preferred_encoder: string;
  video_models: ModelInfo[];
  photo_models: ModelInfo[];
  video_ready: boolean;
  photo_ready: boolean;
  warnings: string[];
}

export interface SegmentSplit {
  seg_index: number;
  start_pts: number;
  end_pts: number | null;
  expected_frames: number;
}

export interface MediaProbe {
  path: string;
  file_name: string;
  media_type: MediaType;
  coded_width: number;
  coded_height: number;
  display_width: number;
  display_height: number;
  rotation: number;
  codec: string;
  pix_fmt: string | null;
  has_b_frames: number;
  r_frame_rate: number;
  avg_frame_rate: number;
  nb_frames: number;
  duration_secs: number;
  file_size: number;
  audio_streams: number;
  subtitle_streams: number;
  is_open_gop: boolean;
  is_vfr: boolean;
  keyframe_timestamps: number[];
  segment_splits: SegmentSplit[];
  pts_90k?: number[];
  thumbnail_path: string | null;
}

export interface TargetOption {
  preset: TargetPreset;
  label: string;
  enabled: boolean;
  target_coded_width: number;
  target_coded_height: number;
  target_display_width: number;
  target_display_height: number;
  scale_ratio: number;
  warning: string | null;
}

export interface UpscalePlan {
  media_type: MediaType;
  target_preset: TargetPreset;
  target_label: string;
  source_coded_width: number;
  source_coded_height: number;
  source_display_width: number;
  source_display_height: number;
  source_short_edge: number;
  target_coded_width: number;
  target_coded_height: number;
  target_display_width: number;
  target_display_height: number;
  scale_ratio: number;
  model: string;
  processor: string;
  engine_scale: number;
  model_native_scale: number;
  engine_output_width: number;
  engine_output_height: number;
  needs_lanczos_downscale: boolean;
  estimated_output_bytes: number;
  estimated_scratch_bytes: number;
  warnings: string[];
  target_options: TargetOption[];
}

export interface DiskSpaceInfo {
  path: string;
  free_bytes: number;
  total_bytes: number;
  required_bytes: number;
  is_sufficient: boolean;
  warning: string | null;
}

export interface EnqueueRequest {
  input_path: string;
  target_preset: string;
  model?: string | null;
  output_mode?: OutputMode | null;
  device_index?: number | null;
  codec?: string | null;
  quality_cq?: number | null;
  interpolate_fps?: number | null;
  denoise_level?: string | null;
  quiet_mode?: boolean | null;
  max_temp_c?: number | null;
}

export interface JobRecord {
  id: string;
  status: JobStatus;
  media_type: MediaType;
  input_path: string;
  output_path: string;
  target_preset: string;
  target_width: number;
  target_height: number;
  model: string;
  processor: string;
  scale_factor: number;
  model_native_scale: number;
  needs_downscale: boolean;
  device_index: number;
  gpu_name: string;
  codec: string;
  quality_cq: number;
  src_width: number;
  src_height: number;
  src_frames: number;
  src_duration_secs: number;
  src_fps: number;
  src_rotation: number;
  src_audio_streams: number;
  src_subtitle_streams: number;
  src_is_vfr: boolean;
  src_has_b_frames: number;
  src_is_open_gop: boolean;
  src_blake3: string | null;
  src_file_size: number;
  src_mtime_ns: number;
  src_audio_hash: string | null;
  src_sub_hash: string | null;
  src_pts_json: string | null;
  total_segments: number;
  completed_segments: number;
  progress: number;
  stage: string;
  work_dir: string | null;
  output_blake3: string | null;
  output_file_size: number | null;
  error_message: string | null;
  queue_order: number;
  created_at: string;
  updated_at: string;
  completed_at: string | null;
  elapsed_secs: number;
  thumbnail_path: string | null;
  interpolate_fps?: number | null;
  denoise_level?: string | null;
  quiet_mode?: boolean;
  max_temp_c?: number | null;
}

export interface JobProgressEvent {
  job_id: string;
  stage: PipelineStage;
  progress_pct: number;
  current_frame: number;
  total_frames: number;
  current_segment: number;
  total_segments: number;
  fps: number | null;
  eta_state: EtaState;
  eta_secs: number | null;
  estimated_finish_utc: string | null;
  elapsed_secs: number;
  active_pid: number | null;
  message: string | null;
}

export interface IntegrityVerificationResult {
  job_id: string;
  output_path: string;
  file_exists: boolean;
  expected_blake3: string | null;
  actual_blake3: string | null;
  matches: boolean;
}

export interface AppSettings {
  output_mode: OutputMode;
  default_video_model: string;
  default_photo_model: string;
  default_target: string;
  selected_device_index: number | null;
  segment_duration_secs: number;
  codec_preference: string;
  quality_cq: number;
  prevent_sleep: boolean;
  quiet_mode: boolean;
  max_temp_c: number | null;
  notifications_enabled?: boolean;
  language: string | null;
  theme: string | null;
  palette: string | null;
}

// Phase 3 Hardware & UX structs (`#[serde(rename_all = "camelCase")]`)

export interface HardwareTelemetry {
  deviceName: string;
  isGpu: boolean;
  computePct: number;
  encodePct: number;
  cpuPct: number;
  vramUsedMb: number;
  vramTotalMb: number;
  tempC: number | null;
  clockMhz: number | null;
  isThrottled: boolean;
  throttleReason: string | null;
  cpuFallbackWarning: boolean;
  activePid: number | null;
}

export interface PreviewResult {
  beforePath: string;
  afterPath: string;
  width: number;
  height: number;
  elapsedMs: number;
}

export interface ModelCompareItem {
  model: string;
  label: string;
  beforePath: string;
  imagePath: string;
  width: number;
  height: number;
  elapsedMs: number;
}

export interface ModelAssetUrl {
  fileName: string;
  url: string;
}

export interface OptionalModelEntry {
  id: string;
  name: string;
  category: 'face_restoration' | 'upscale' | string;
  license: string;
  requiresNonCommercialNotice: boolean;
  nonCommercialNotice: string | null;
  description: string;
  approxSizeMb: number;
  installed: boolean;
  installPath: string | null;
  assets: ModelAssetUrl[];
}

export interface CacheClearResult {
  filesRemoved: number;
  bytesFreed: number;
}

export interface DragDropEventPayload {
  type: 'enter' | 'over' | 'drop' | 'leave';
  paths: string[];
}

// ============================================================================
// Constants & Helpers
// ============================================================================

export const DEFAULT_APP_SETTINGS: AppSettings = {
  output_mode: { mode: 'beside_source' },
  default_video_model: 'realesr-animevideov3',
  default_photo_model: 'realesrgan-x4plus',
  default_target: '1440p',
  selected_device_index: null,
  segment_duration_secs: 15,
  codec_preference: 'auto',
  quality_cq: 20,
  prevent_sleep: true,
  quiet_mode: false,
  max_temp_c: 80,
  notifications_enabled: true,
  language: null,
  theme: null,
  palette: null
};

export const VIDEO_EXTENSIONS = ['mp4', 'mkv', 'mov', 'avi', 'webm', 'm4v', 'ts', 'flv'] as const;
export const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'tif', 'tiff', 'avif'] as const;
export const ALL_MEDIA_EXTENSIONS = [...VIDEO_EXTENSIONS, ...IMAGE_EXTENSIONS] as const;

export function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    '__TAURI_INTERNALS__' in (window as unknown as Record<string, unknown>)
  );
}

export function toAssetUrl(localPath: string | null | undefined): string | null {
  if (!localPath) return null;
  const trimmed = localPath.trim();
  if (!trimmed) return null;
  if (
    trimmed.startsWith('http://') ||
    trimmed.startsWith('https://') ||
    trimmed.startsWith('blob:') ||
    trimmed.startsWith('data:') ||
    trimmed.startsWith('asset://')
  ) {
    return trimmed;
  }
  if (!isTauriRuntime()) {
    return null;
  }
  try {
    return convertFileSrc(trimmed);
  } catch {
    return null;
  }
}

export function getFileExtension(path: string): string {
  const clean = path.split(/[?#]/)[0] ?? '';
  const dot = clean.lastIndexOf('.');
  if (dot < 0) return '';
  return clean.slice(dot + 1).toLowerCase();
}

export function getFileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function getParentDir(path: string): string {
  const normalized = path.replace(/[\\/]+$/, '');
  const idx = Math.max(normalized.lastIndexOf('\\'), normalized.lastIndexOf('/'));
  return idx > 0 ? normalized.slice(0, idx) : normalized;
}

export function isSupportedMediaPath(path: string): boolean {
  const ext = getFileExtension(path);
  return (ALL_MEDIA_EXTENSIONS as readonly string[]).includes(ext);
}

export function isVideoPath(path: string): boolean {
  const ext = getFileExtension(path);
  return (VIDEO_EXTENSIONS as readonly string[]).includes(ext);
}

export function formatShortTimecode(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) return '00:00';
  const rounded = Math.floor(totalSeconds);
  const hours = Math.floor(rounded / 3600);
  const minutes = Math.floor((rounded % 3600) / 60);
  const seconds = rounded % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds)}` : `${pad(minutes)}:${pad(seconds)}`;
}

/**
 * Mirrors Rust `fallback_ms_per_megapixel` priors for immediate Studio ETA preview.
 */
export function estimateInitialEtaSeconds(
  mediaType: MediaType,
  srcWidth: number,
  srcHeight: number,
  totalFrames: number,
  model: string,
  scale: number
): number {
  let msPerMp = 1200;
  if (mediaType === 'video') {
    if (model === 'realesr-animevideov3') {
      msPerMp = scale === 2 ? 1114 : scale === 3 ? 1253 : 1500;
    } else if (model.startsWith('realcugan')) {
      msPerMp = scale === 2 ? 1055 : scale === 3 ? 2222 : 2800;
    } else if (model === 'realesrgan-plus' || model === 'realesrgan-plus-anime') {
      msPerMp = 34540;
    }
  } else {
    if (model === 'realesrgan-x4plus' || model === 'realesrgan-x4plus-anime') {
      msPerMp = 38000;
    } else if (model === 'realesr-animevideov3-x2') {
      msPerMp = 2630;
    } else if (model === 'realesr-animevideov3-x3') {
      msPerMp = 2950;
    } else if (model === 'realesr-animevideov3-x4') {
      msPerMp = 3230;
    } else {
      msPerMp = 12000;
    }
  }
  const mp = (srcWidth * srcHeight) / 1_000_000;
  const units = mediaType === 'video' ? Math.max(1, totalFrames) : 1;
  return Math.max(1, (mp * msPerMp * units) / 1000);
}

// ============================================================================
// Phase 1 Window Helpers
// ============================================================================

export async function showMainWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invoke<void>('show_main_window');
  } catch {
    // Ignore outside Tauri
  }
}

// ============================================================================
// Phase 2 IPC Wrappers
// ============================================================================

export async function getEngineStatus(): Promise<EngineStatus> {
  if (!isTauriRuntime()) {
    return {
      tools: {
        video2x: null,
        upscayl_bin: null,
        ffmpeg: null,
        ffprobe: null,
        models_dir: null
      },
      video2x_version: null,
      ffmpeg_version: null,
      devices: [],
      default_device_index: 0,
      available_encoders: ['hevc_nvenc', 'h264_nvenc', 'libx265', 'libx264'],
      preferred_encoder: 'hevc_nvenc',
      video_models: [
        {
          id: 'realesr-animevideov3',
          label: 'Real-ESRGAN Fast Video (v3)',
          processor: 'realesrgan',
          supported_scales: [2, 3, 4],
          media_type: 'video'
        },
        {
          id: 'realesrgan-plus',
          label: 'Real-ESRGAN Plus (4x High Detail)',
          processor: 'realesrgan',
          supported_scales: [4],
          media_type: 'video'
        },
        {
          id: 'realesrgan-plus-anime',
          label: 'Real-ESRGAN Plus Anime (4x)',
          processor: 'realesrgan',
          supported_scales: [4],
          media_type: 'video'
        },
        {
          id: 'realcugan-se',
          label: 'Real-CUGAN SE (Animation)',
          processor: 'realcugan',
          supported_scales: [2, 3, 4],
          media_type: 'video'
        },
        {
          id: 'realcugan-pro',
          label: 'Real-CUGAN Pro (Animation)',
          processor: 'realcugan',
          supported_scales: [2, 3],
          media_type: 'video'
        }
      ],
      photo_models: [
        {
          id: 'realesrgan-x4plus',
          label: 'Real-ESRGAN x4 Plus (Photo)',
          processor: 'upscayl-bin',
          supported_scales: [2, 3, 4],
          media_type: 'image'
        },
        {
          id: 'realesrgan-x4plus-anime',
          label: 'Real-ESRGAN x4 Plus Anime',
          processor: 'upscayl-bin',
          supported_scales: [2, 3, 4],
          media_type: 'image'
        },
        {
          id: 'realesr-animevideov3-x2',
          label: 'Real-ESRGAN Fast v3 (2x)',
          processor: 'upscayl-bin',
          supported_scales: [2],
          media_type: 'image'
        },
        {
          id: 'realesr-animevideov3-x4',
          label: 'Real-ESRGAN Fast v3 (4x)',
          processor: 'upscayl-bin',
          supported_scales: [4],
          media_type: 'image'
        }
      ],
      video_ready: false,
      photo_ready: false,
      warnings: []
    };
  }
  return invoke<EngineStatus>('get_engine_status');
}

export async function probeMedia(path: string): Promise<MediaProbe> {
  return invoke<MediaProbe>('probe_media', { path });
}

export async function planUpscale(
  probe: MediaProbe,
  targetPreset: TargetPreset,
  model: string
): Promise<UpscalePlan> {
  return invoke<UpscalePlan>('plan_upscale', { probe, targetPreset, model });
}

export async function checkDiskSpace(path: string, requiredBytes: number): Promise<DiskSpaceInfo> {
  return invoke<DiskSpaceInfo>('check_disk_space', {
    path,
    requiredBytes: Math.max(0, Math.round(requiredBytes))
  });
}

export async function enqueueJob(request: EnqueueRequest): Promise<JobRecord> {
  return invoke<JobRecord>('enqueue_job', { request });
}

export async function listJobs(): Promise<JobRecord[]> {
  if (!isTauriRuntime()) return [];
  return invoke<JobRecord[]>('list_jobs');
}

export async function reorderJobs(orderedIds: string[]): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('reorder_jobs', { orderedIds });
}

export async function pauseJob(jobId: string, mode: PauseMode = 'instant'): Promise<JobRecord> {
  return invoke<JobRecord>('pause_job', { jobId, mode });
}

export async function resumeJob(jobId: string): Promise<JobRecord> {
  return invoke<JobRecord>('resume_job', { jobId });
}

export async function cancelJob(jobId: string): Promise<JobRecord> {
  return invoke<JobRecord>('cancel_job', { jobId });
}

export async function removeJob(jobId: string): Promise<boolean> {
  return invoke<boolean>('remove_job', { jobId });
}

export async function listResumableJobs(): Promise<JobRecord[]> {
  if (!isTauriRuntime()) return [];
  return invoke<JobRecord[]>('list_resumable_jobs');
}

export async function listHistory(): Promise<JobRecord[]> {
  if (!isTauriRuntime()) return [];
  return invoke<JobRecord[]>('list_history');
}

export async function deleteHistoryItem(jobId: string, deleteFile = false): Promise<boolean> {
  return invoke<boolean>('delete_history_item', { jobId, deleteFile });
}

export async function verifyHistoryIntegrity(
  jobId: string
): Promise<IntegrityVerificationResult> {
  return invoke<IntegrityVerificationResult>('verify_history_integrity', { jobId });
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) return { ...DEFAULT_APP_SETTINGS };
  const loaded = await invoke<AppSettings>('get_settings');
  return {
    ...DEFAULT_APP_SETTINGS,
    ...loaded,
    notifications_enabled: loaded.notifications_enabled ?? true
  };
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('save_settings', { settings });
}

// ============================================================================
// Phase 3 IPC Wrappers (Hardware Telemetry, Preview, OS Shell)
// ============================================================================

export async function getHardwareTelemetry(): Promise<HardwareTelemetry | null> {
  if (!isTauriRuntime()) return null;
  try {
    return await invoke<HardwareTelemetry>('get_hardware_telemetry');
  } catch {
    return null;
  }
}

export async function getSystemReport(): Promise<string> {
  if (!isTauriRuntime()) {
    return '# Fovea System Report\n\nRunning in browser preview mode (Tauri backend unavailable).';
  }
  return invoke<string>('get_system_report');
}

export async function generateSingleFramePreview(params: {
  path: string;
  timestampSecs: number;
  targetPreset: TargetPreset;
  model: string;
}): Promise<PreviewResult> {
  return invoke<PreviewResult>('generate_single_frame_preview', {
    path: params.path,
    timestampSecs: params.timestampSecs,
    targetPreset: params.targetPreset,
    model: params.model
  });
}

export async function compareModelsFrame(params: {
  path: string;
  timestampSecs: number;
  targetPreset: TargetPreset;
}): Promise<ModelCompareItem[]> {
  return invoke<ModelCompareItem[]>('compare_models_frame', {
    path: params.path,
    timestampSecs: params.timestampSecs,
    targetPreset: params.targetPreset
  });
}

export async function cancelPreview(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('cancel_preview');
}

export async function openLogsFolder(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('open_logs_folder');
}

export async function getOptionalModels(): Promise<OptionalModelEntry[]> {
  if (!isTauriRuntime()) return [];
  return invoke<OptionalModelEntry[]>('get_optional_models');
}

export async function downloadOptionalModel(
  modelId: string,
  acceptedLicense: boolean
): Promise<OptionalModelEntry> {
  return invoke<OptionalModelEntry>('download_optional_model', {
    modelId,
    acceptedLicense
  });
}

export async function revealInExplorer(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('reveal_in_explorer', { path });
}

export async function saveAsCopy(src: string, dst: string): Promise<number> {
  return invoke<number>('save_as_copy', { src, dst });
}

export async function clearThumbnailCache(): Promise<CacheClearResult> {
  if (!isTauriRuntime()) {
    return { filesRemoved: 0, bytesFreed: 0 };
  }
  return invoke<CacheClearResult>('clear_thumbnail_cache');
}

// ============================================================================
// Native Dialogs & Desktop Notifications
// ============================================================================

export async function pickMediaFiles(multiple = true): Promise<string[] | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    multiple,
    directory: false,
    filters: [
      {
        name: 'Media Files',
        extensions: [...ALL_MEDIA_EXTENSIONS]
      },
      {
        name: 'Videos',
        extensions: [...VIDEO_EXTENSIONS]
      },
      {
        name: 'Images',
        extensions: [...IMAGE_EXTENSIONS]
      }
    ]
  });
  if (!result) return null;
  if (Array.isArray(result)) {
    return result.filter((p): p is string => typeof p === 'string' && p.length > 0);
  }
  return typeof result === 'string' && result.length > 0 ? [result] : null;
}

export async function pickFolder(defaultPath?: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const result = await openDialog({
    directory: true,
    multiple: false,
    defaultPath: defaultPath || undefined
  });
  return typeof result === 'string' && result.length > 0 ? result : null;
}

export async function pickSaveFilePath(defaultName: string, extension?: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const ext = extension?.replace(/^\./, '').toLowerCase();
  const result = await saveDialog({
    defaultPath: defaultName,
    filters: ext ? [{ name: ext.toUpperCase(), extensions: [ext] }] : undefined
  });
  return typeof result === 'string' && result.length > 0 ? result : null;
}

export async function notifyDesktop(title: string, body: string): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    let granted = await isPermissionGranted();
    if (!granted) {
      const perm = await requestPermission();
      granted = perm === 'granted';
    }
    if (granted) {
      sendNotification({ title, body });
    }
  } catch {
    // Graceful no-op if OS blocks notifications
  }
}

// ============================================================================
// Event Listeners (10 Hz job-progress, 1 Hz hardware-telemetry, Native DnD)
// ============================================================================

export async function listenJobProgress(
  handler: (event: JobProgressEvent) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<JobProgressEvent>('job-progress', (ev) => {
    handler(ev.payload);
  });
}

export async function listenHardwareTelemetry(
  handler: (telemetry: HardwareTelemetry) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<HardwareTelemetry>('hardware-telemetry', (ev) => {
    handler(ev.payload);
  });
}

export async function listenWindowDragDrop(
  handler: (payload: DragDropEventPayload) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  try {
    const webview = getCurrentWebview();
    return await webview.onDragDropEvent((ev) => {
      const p = ev.payload;
      if (p.type === 'enter') {
        handler({ type: 'enter', paths: p.paths });
      } else if (p.type === 'over') {
        handler({ type: 'over', paths: [] });
      } else if (p.type === 'drop') {
        handler({ type: 'drop', paths: p.paths });
      } else {
        handler({ type: 'leave', paths: [] });
      }
    });
  } catch {
    return () => {};
  }
}
