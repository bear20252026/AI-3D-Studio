//! 当前进程资源指标：RSS、虚拟内存字节数与线程数。
//!
//! 取值来源记录在 [`ProcessMetrics::source`]：真实值（`procfs` / `win32`）与
//! 明确回退值（`fallback-*`）可区分；回退路径下字段为 0，但 `source` 标明
//! 未取到真实值，不允许把 0 当作“真实空闲”上报。

use serde::{Deserialize, Serialize};

/// 进程资源指标快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessMetrics {
    /// 进程 PID。
    pub pid: u32,
    /// 常驻物理内存（RSS）字节数。
    pub rss_bytes: u64,
    /// 地址空间 / 提交内存字节数。
    pub virtual_bytes: u64,
    /// 线程数。
    pub threads: u64,
    /// 采集来源：`procfs` / `win32` / `fallback-mach` / `fallback-unsupported`。
    pub source: &'static str,
}

/// 读取当前进程指标。
pub fn current_process_metrics() -> ProcessMetrics {
    let pid = std::process::id();
    #[cfg(target_os = "linux")]
    {
        linux_metrics(pid)
    }
    #[cfg(target_os = "windows")]
    {
        windows_metrics(pid)
    }
    #[cfg(target_os = "macos")]
    {
        ProcessMetrics {
            pid,
            rss_bytes: 0,
            virtual_bytes: 0,
            threads: 0,
            source: "fallback-mach",
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        ProcessMetrics {
            pid,
            rss_bytes: 0,
            virtual_bytes: 0,
            threads: 0,
            source: "fallback-unsupported",
        }
    }
}

#[cfg(target_os = "linux")]
fn linux_metrics(pid: u32) -> ProcessMetrics {
    let mut rss = 0u64;
    let mut virt = 0u64;
    let mut threads = 0u64;
    const PAGE: u64 = 4096;

    if let Ok(statm) = std::fs::read_to_string("/proc/self/statm") {
        let parts: Vec<&str> = statm.split_whitespace().collect();
        if let Some(v) = parts.first().and_then(|s| s.parse::<u64>().ok()) {
            virt = v.saturating_mul(PAGE);
        }
        if let Some(r) = parts.get(1).and_then(|s| s.parse::<u64>().ok()) {
            rss = r.saturating_mul(PAGE);
        }
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Threads:") {
                threads = rest.trim().parse().unwrap_or(0);
            }
        }
    }
    ProcessMetrics {
        pid,
        rss_bytes: rss,
        virtual_bytes: virt,
        threads,
        source: "procfs",
    }
}

#[cfg(target_os = "windows")]
fn windows_metrics(pid: u32) -> ProcessMetrics {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
    };
    // 伪句柄无需 CloseHandle；GetProcessMemoryInfo 失败则保持 0 并标注来源。
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };

    let mut threads = 0u64;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if !snapshot.is_null() {
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        if unsafe { Thread32First(snapshot, &mut entry) } != 0 {
            loop {
                if entry.th32OwnerProcessID == pid {
                    threads += 1;
                }
                if unsafe { Thread32Next(snapshot, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe { CloseHandle(snapshot) };
    }

    if ok == 0 {
        return ProcessMetrics {
            pid,
            rss_bytes: 0,
            virtual_bytes: 0,
            threads,
            source: "fallback-win32",
        };
    }
    ProcessMetrics {
        pid,
        rss_bytes: counters.WorkingSetSize as u64,
        virtual_bytes: counters.PagefileUsage as u64,
        threads,
        source: "win32",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_metrics_are_self_consistent() {
        let m = current_process_metrics();
        assert_eq!(m.pid, std::process::id());
        // 线程数至少包含当前测试线程；回退来源除外。
        if m.source == "procfs" || m.source == "win32" {
            assert!(m.threads >= 1, "真实指标线程数不应为 0: {m:?}");
        }
        // source 必须是可区分的来源标识，而不是空串。
        assert!(!m.source.is_empty());
    }
}
