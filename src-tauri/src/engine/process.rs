use crate::engine::{EngineError, EngineResult};
use std::ffi::OsStr;
use std::process::Command as StdCommand;
#[cfg(windows)]
use std::sync::mpsc;
#[cfg(windows)]
use std::thread::JoinHandle;
use tokio::process::Command as TokioCommand;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Create a `std::process::Command` configured with `CREATE_NO_WINDOW` on Windows.
pub fn command_no_window<S: AsRef<OsStr>>(program: S) -> StdCommand {
    command_with_priority(program, false)
}

/// Create a `std::process::Command` configured with `CREATE_NO_WINDOW` and optional
/// below-normal scheduling priority (used in Quiet / Thermal Mode).
pub fn command_with_priority<S: AsRef<OsStr>>(program: S, below_normal: bool) -> StdCommand {
    let mut cmd = StdCommand::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let flags = if below_normal {
            CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        } else {
            CREATE_NO_WINDOW
        };
        cmd.creation_flags(flags);
    }
    #[cfg(unix)]
    {
        if below_normal {
            use std::os::unix::process::CommandExt;
            unsafe {
                cmd.pre_exec(|| {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                    Ok(())
                });
            }
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = below_normal;
    }
    cmd
}

/// Create a `tokio::process::Command` configured with `CREATE_NO_WINDOW` on Windows.
pub fn tokio_command_no_window<S: AsRef<OsStr>>(program: S) -> TokioCommand {
    tokio_command_with_priority(program, false)
}

/// Create a `tokio::process::Command` configured with `CREATE_NO_WINDOW` and optional
/// below-normal scheduling priority (used in Quiet / Thermal Mode).
pub fn tokio_command_with_priority<S: AsRef<OsStr>>(
    program: S,
    below_normal: bool,
) -> TokioCommand {
    let mut cmd = TokioCommand::new(program);
    #[cfg(windows)]
    {
        let flags = if below_normal {
            CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        } else {
            CREATE_NO_WINDOW
        };
        cmd.creation_flags(flags);
    }
    #[cfg(unix)]
    {
        if below_normal {
            unsafe {
                cmd.pre_exec(|| {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                    Ok(())
                });
            }
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = below_normal;
    }
    cmd
}

#[cfg(windows)]
mod platform_proc {
    use super::*;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{
        OpenProcess, TerminateProcess, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
    };

    #[link(name = "ntdll")]
    extern "system" {
        fn NtSuspendProcess(process_handle: HANDLE) -> i32;
        fn NtResumeProcess(process_handle: HANDLE) -> i32;
    }

    pub fn suspend_process(pid: u32) -> EngineResult<()> {
        unsafe {
            let handle = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid).map_err(|e| {
                EngineError::ProcessControl(format!("OpenProcess(suspend, pid={pid}): {e}"))
            })?;
            let status = NtSuspendProcess(handle);
            let _ = CloseHandle(handle);
            if status != 0 {
                return Err(EngineError::ProcessControl(format!(
                    "NtSuspendProcess(pid={pid}) failed with NTSTATUS=0x{:08x}",
                    status as u32
                )));
            }
            Ok(())
        }
    }

    pub fn resume_process(pid: u32) -> EngineResult<()> {
        unsafe {
            let handle = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid).map_err(|e| {
                EngineError::ProcessControl(format!("OpenProcess(resume, pid={pid}): {e}"))
            })?;
            let status = NtResumeProcess(handle);
            let _ = CloseHandle(handle);
            if status != 0 {
                return Err(EngineError::ProcessControl(format!(
                    "NtResumeProcess(pid={pid}) failed with NTSTATUS=0x{:08x}",
                    status as u32
                )));
            }
            Ok(())
        }
    }

    pub fn terminate_process(pid: u32) -> EngineResult<()> {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| {
                EngineError::ProcessControl(format!("OpenProcess(terminate, pid={pid}): {e}"))
            })?;
            let res = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
            if let Err(e) = res {
                return Err(EngineError::ProcessControl(format!(
                    "TerminateProcess(pid={pid}): {e}"
                )));
            }
            Ok(())
        }
    }
}

#[cfg(unix)]
mod platform_proc {
    use super::*;

    pub fn suspend_process(pid: u32) -> EngineResult<()> {
        let rc = unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return Err(EngineError::ProcessControl(format!(
                "kill(SIGSTOP, pid={pid}) failed: {err}"
            )));
        }
        Ok(())
    }

    pub fn resume_process(pid: u32) -> EngineResult<()> {
        let rc = unsafe { libc::kill(pid as libc::pid_t, libc::SIGCONT) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return Err(EngineError::ProcessControl(format!(
                "kill(SIGCONT, pid={pid}) failed: {err}"
            )));
        }
        Ok(())
    }

    pub fn terminate_process(pid: u32) -> EngineResult<()> {
        let raw_pid = pid as libc::pid_t;
        let rc = unsafe { libc::kill(raw_pid, libc::SIGTERM) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                return Ok(());
            }
            return Err(EngineError::ProcessControl(format!(
                "kill(SIGTERM, pid={pid}) failed: {err}"
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        if unsafe { libc::kill(raw_pid, 0) } == 0 {
            let _ = unsafe { libc::kill(raw_pid, libc::SIGKILL) };
        }
        Ok(())
    }
}

#[cfg(not(any(windows, unix)))]
mod platform_proc {
    use super::*;
    pub fn suspend_process(_pid: u32) -> EngineResult<()> {
        Ok(())
    }
    pub fn resume_process(_pid: u32) -> EngineResult<()> {
        Ok(())
    }
    pub fn terminate_process(_pid: u32) -> EngineResult<()> {
        Ok(())
    }
}

pub use platform_proc::{resume_process, suspend_process, terminate_process};

/// Cross-platform RAII sleep-prevention guard:
/// - Windows: dedicated OS thread holding `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)`
///   (cleared automatically on drop).
/// - macOS: spawns `caffeinate -i -w <self_pid>` and kills it on drop (also auto-exits if Fovea exits).
#[cfg(windows)]
pub struct SleepGuard {
    tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(windows)]
impl SleepGuard {
    pub fn acquire() -> Self {
        let (tx, rx) = mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name("fovea-sleep-guard".to_string())
            .spawn(move || {
                unsafe {
                    use windows::Win32::System::Power::{
                        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
                    };
                    let _ = SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                }

                // Wait until guard is dropped
                let _ = rx.recv();

                unsafe {
                    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
                    let _ = SetThreadExecutionState(ES_CONTINUOUS);
                }
            })
            .ok();

        Self {
            tx: Some(tx),
            handle,
        }
    }
}

#[cfg(windows)]
impl Drop for SleepGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(target_os = "macos")]
pub struct SleepGuard {
    child: Option<std::process::Child>,
}

#[cfg(target_os = "macos")]
impl SleepGuard {
    pub fn acquire() -> Self {
        let self_pid = std::process::id().to_string();
        let child = StdCommand::new("caffeinate")
            .args(["-i", "-w", &self_pid])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
        Self { child }
    }
}

#[cfg(target_os = "macos")]
impl Drop for SleepGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub struct SleepGuard;

#[cfg(not(any(windows, target_os = "macos")))]
impl SleepGuard {
    pub fn acquire() -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_guard_acquires_and_drops_cleanly() {
        let guard = SleepGuard::acquire();
        std::thread::sleep(std::time::Duration::from_millis(15));
        drop(guard);
    }
}
