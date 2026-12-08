//! Process actions. Kept free of UI code so the same functions can be reused by a CLI later.

use sysinfo::{Pid, ProcessesToUpdate, System};

/// Ends a process. Returns a user-facing error message on failure.
pub fn end_task(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("无效的 PID".to_string());
    }
    let pid = Pid::from_u32(pid);
    let mut system = System::new().map_err(|error| format!("无法读取进程信息：{error}"))?;
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    match system.process(pid) {
        Some(process) => {
            if process.kill() {
                Ok(())
            } else {
                Err(format!(
                    "系统拒绝结束进程 {}（可能需要管理员权限）",
                    pid.as_u32()
                ))
            }
        }
        None => Err(format!("进程 {} 已经退出", pid.as_u32())),
    }
}
