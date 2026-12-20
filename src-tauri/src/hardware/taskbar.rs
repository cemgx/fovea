use crate::engine::eta::JobProgressEvent;
use crate::engine::PipelineStage;
use std::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarState {
    NoProgress,
    Indeterminate,
    Normal { completed: u64, total: u64 },
    Paused { completed: u64, total: u64 },
    Error { completed: u64, total: u64 },
}

/// Pure mapping from a `JobProgressEvent` to a Windows taskbar progress state.
pub fn taskbar_state_from_event(ev: &JobProgressEvent) -> TaskbarState {
    const TOTAL: u64 = 1000;
    let completed = ((ev.progress_pct.clamp(0.0, 100.0) / 100.0) * TOTAL as f64).round() as u64;

    match ev.stage {
        PipelineStage::Probe | PipelineStage::Stage => {
            if completed == 0 {
                TaskbarState::Indeterminate
            } else {
                TaskbarState::Normal {
                    completed: completed.max(10),
                    total: TOTAL,
                }
            }
        }
        PipelineStage::Upscale | PipelineStage::Finalize => TaskbarState::Normal {
            completed: completed.clamp(1, TOTAL),
            total: TOTAL,
        },
        PipelineStage::Paused | PipelineStage::Cooling => TaskbarState::Paused {
            completed: completed.clamp(1, TOTAL),
            total: TOTAL,
        },
        PipelineStage::Failed => TaskbarState::Error {
            completed: completed.clamp(100, TOTAL),
            total: TOTAL,
        },
        PipelineStage::Completed | PipelineStage::Cancelled | PipelineStage::Queued => {
            TaskbarState::NoProgress
        }
    }
}

/// Thread-safe handle to a dedicated COM STA worker managing Win32 `ITaskbarList3`.
#[derive(Clone)]
pub struct TaskbarProgress {
    tx: Option<mpsc::Sender<TaskbarState>>,
}

impl TaskbarProgress {
    pub fn noop() -> Self {
        Self { tx: None }
    }

    #[cfg(windows)]
    pub fn new_for_hwnd(raw_hwnd: isize) -> Self {
        if raw_hwnd == 0 {
            return Self::noop();
        }
        let (tx, rx) = mpsc::channel::<TaskbarState>();
        let spawned = std::thread::Builder::new()
            .name("fovea-taskbar-progress".to_string())
            .spawn(move || {
                win_taskbar::run_sta_loop(raw_hwnd, rx);
            });
        match spawned {
            Ok(_) => Self { tx: Some(tx) },
            Err(_) => Self::noop(),
        }
    }

    #[cfg(not(windows))]
    pub fn new_for_hwnd(_raw_hwnd: isize) -> Self {
        Self::noop()
    }

    pub fn set_state(&self, state: TaskbarState) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(state);
        }
    }

    pub fn update_from_event(&self, ev: &JobProgressEvent) {
        self.set_state(taskbar_state_from_event(ev));
    }

    pub fn clear(&self) {
        self.set_state(TaskbarState::NoProgress);
    }
}

#[cfg(windows)]
mod win_taskbar {
    use super::TaskbarState;
    use std::ffi::c_void;
    use std::sync::mpsc::Receiver;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL,
        TBPF_PAUSED,
    };

    pub fn run_sta_loop(raw_hwnd: isize, rx: Receiver<TaskbarState>) {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let com_initialized = hr.is_ok();

            let taskbar: Result<ITaskbarList3, _> =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);

            let Ok(taskbar) = taskbar else {
                if com_initialized {
                    CoUninitialize();
                }
                return;
            };

            if taskbar.HrInit().is_err() {
                if com_initialized {
                    CoUninitialize();
                }
                return;
            }

            let hwnd = HWND(raw_hwnd as *mut c_void);
            while let Ok(state) = rx.recv() {
                // Drain queued updates to apply the latest state without backlog
                let mut latest = state;
                while let Ok(next) = rx.try_recv() {
                    latest = next;
                }

                match latest {
                    TaskbarState::NoProgress => {
                        let _ = taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS);
                    }
                    TaskbarState::Indeterminate => {
                        let _ = taskbar.SetProgressState(hwnd, TBPF_INDETERMINATE);
                    }
                    TaskbarState::Normal { completed, total } => {
                        let _ = taskbar.SetProgressState(hwnd, TBPF_NORMAL);
                        let _ = taskbar.SetProgressValue(hwnd, completed, total);
                    }
                    TaskbarState::Paused { completed, total } => {
                        let _ = taskbar.SetProgressState(hwnd, TBPF_PAUSED);
                        let _ = taskbar.SetProgressValue(hwnd, completed, total);
                    }
                    TaskbarState::Error { completed, total } => {
                        let _ = taskbar.SetProgressState(hwnd, TBPF_ERROR);
                        let _ = taskbar.SetProgressValue(hwnd, completed, total);
                    }
                }
            }

            let _ = taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS);
            drop(taskbar);
            if com_initialized {
                CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::eta::EtaState;

    fn sample_event(stage: PipelineStage, progress_pct: f64) -> JobProgressEvent {
        JobProgressEvent {
            job_id: "job-1".to_string(),
            stage,
            progress_pct,
            current_frame: 50,
            total_frames: 100,
            current_segment: 1,
            total_segments: 2,
            fps: Some(2.0),
            eta_state: EtaState::Estimated,
            eta_secs: Some(25.0),
            estimated_finish_utc: None,
            elapsed_secs: 25.0,
            active_pid: Some(1234),
            message: None,
        }
    }

    #[test]
    fn maps_pipeline_stages_to_taskbar_states() {
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Probe, 0.0)),
            TaskbarState::Indeterminate
        );
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Upscale, 42.5)),
            TaskbarState::Normal {
                completed: 425,
                total: 1000
            }
        );
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Paused, 50.0)),
            TaskbarState::Paused {
                completed: 500,
                total: 1000
            }
        );
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Failed, 60.0)),
            TaskbarState::Error {
                completed: 600,
                total: 1000
            }
        );
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Completed, 100.0)),
            TaskbarState::NoProgress
        );
        assert_eq!(
            taskbar_state_from_event(&sample_event(PipelineStage::Cancelled, 20.0)),
            TaskbarState::NoProgress
        );
    }
}
