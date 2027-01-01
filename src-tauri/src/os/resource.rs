//! 进程树资源与 GPU 占用原语（OS 接口层）：Toolhelp 进程树 + CPU / 工作集 + PDH GPU Engine。

use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::size_of;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
};
use windows::core::{PCWSTR, PWSTR};

/// 当前进程及其全部后代的 CPU 时间（100ns）与私有工作集（字节）快照。
#[derive(Debug, Clone)]
pub(crate) struct ProcessTreeRaw {
    pub(crate) cpu_100ns: u64,
    pub(crate) private_working_set_bytes: u64,
    pub(crate) pids: Vec<u32>,
}

fn filetime_u64(time: &FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

fn snapshot_processes() -> Option<Vec<(u32, u32)>> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut result = Process32FirstW(snapshot, &mut entry);
        while result.is_ok() {
            rows.push((entry.th32ProcessID, entry.th32ParentProcessID));
            result = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        Some(rows)
    }
}

fn descendant_pids(root: u32, rows: &[(u32, u32)]) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, parent) in rows {
        if pid != parent {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    seen.insert(root);
    queue.push_back(root);
    while let Some(pid) = queue.pop_front() {
        result.push(pid);
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if seen.insert(kid) {
                    queue.push_back(kid);
                }
            }
        }
    }
    result
}

fn sample_process(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let times = GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user);
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        let memory = GetProcessMemoryInfo(
            process,
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        );
        let _ = CloseHandle(process);
        times.ok()?;
        memory.ok()?;
        let cpu = filetime_u64(&kernel).saturating_add(filetime_u64(&user));
        Some((cpu, counters.PrivateWorkingSetSize as u64))
    }
}

const TREE_REFRESH: Duration = Duration::from_millis(500);

/// 进程树采样器：子进程拓扑低频刷新，CPU / 工作集每拍读取缓存 pid。
pub(crate) struct ProcessTreeSampler {
    pids: Vec<u32>,
    refresh_at: Option<Instant>,
}

impl ProcessTreeSampler {
    pub(crate) fn new() -> Self {
        Self {
            pids: Vec::new(),
            refresh_at: None,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.pids.clear();
        self.refresh_at = None;
    }

    /// 采样当前进程树的累计 CPU 时间与工作集；快照失败返回 None。
    pub(crate) fn sample(&mut self) -> Option<ProcessTreeRaw> {
        let should_refresh = match self.refresh_at {
            None => true,
            Some(at) => Instant::now() >= at,
        };
        if should_refresh {
            let rows = snapshot_processes()?;
            self.pids = descendant_pids(unsafe { GetCurrentProcessId() }, &rows);
            self.refresh_at = Some(Instant::now() + TREE_REFRESH);
        }
        let mut cpu_100ns = 0u64;
        let mut private_working_set_bytes = 0u64;
        let mut opened = 0usize;
        for &pid in &self.pids {
            if let Some((cpu, private_working_set)) = sample_process(pid) {
                cpu_100ns = cpu_100ns.saturating_add(cpu);
                private_working_set_bytes =
                    private_working_set_bytes.saturating_add(private_working_set);
                opened += 1;
            }
        }
        (opened > 0).then_some(ProcessTreeRaw {
            cpu_100ns,
            private_working_set_bytes,
            pids: self.pids.clone(),
        })
    }
}

/// CPU 增量换算为 core 数（1 core = 一个核心满载）；墙钟为 0 或计数回退返回 None。
pub(crate) fn cpu_cores(prev_100ns: u64, cur_100ns: u64, wall_100ns: u64) -> Option<f64> {
    if wall_100ns == 0 || cur_100ns < prev_100ns {
        return None;
    }
    Some((cur_100ns - prev_100ns) as f64 / wall_100ns as f64)
}

/// 字节转 MiB。
pub(crate) fn mem_mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

/// 解析 PDH GPU Engine 实例名：`pid_<n>_luid_..._eng_<n>_engtype_<type>`。
pub(crate) fn parse_gpu_instance(name: &str) -> Option<(u32, bool)> {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix("pid_")?;
    let pid = rest.split('_').next()?.parse::<u32>().ok()?;
    let is_3d = lower.contains("_engtype_3d");
    Some((pid, is_3d))
}

/// 对属于树内 pid 且为 3D 引擎的实例利用率求和。
pub(crate) fn sum_gpu_usage(items: &[(String, f64)], pids: &[u32]) -> f64 {
    let tree: HashSet<u32> = pids.iter().copied().collect();
    items
        .iter()
        .filter(|(name, _)| {
            parse_gpu_instance(name).is_some_and(|(pid, is_3d)| is_3d && tree.contains(&pid))
        })
        .map(|(_, value)| *value)
        .sum()
}

fn wide_ptr_to_string(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    unsafe {
        while *ptr.0.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, length))
    }
}

/// PDH GPU Engine 查询封装；初始化失败永久不可用。
pub(crate) struct GpuMeter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl GpuMeter {
    pub(crate) fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if status != 0 {
            return None;
        }
        let path: Vec<u16> = r"\GPU Engine(*)\Utilization Percentage"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut counter = PDH_HCOUNTER::default();
        let status =
            unsafe { PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) };
        if status != 0 {
            unsafe {
                let _ = PdhCloseQuery(query);
            }
            return None;
        }
        Some(Self { query, counter })
    }

    /// 采一拍并返回树内 3D 利用率总和（%）；单拍失败返回 None。
    pub(crate) fn sample(&mut self, pids: &[u32]) -> Option<f64> {
        let status = unsafe { PdhCollectQueryData(self.query) };
        if status != 0 {
            return None;
        }
        let mut size = 0u32;
        let mut count = 0u32;
        let status = unsafe {
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None)
        };
        if status == 0 {
            return Some(0.0);
        }
        if status != PDH_MORE_DATA || size == 0 {
            return None;
        }
        let item_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let capacity = (size as usize).div_ceil(item_size);
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); capacity];
        let mut count = 0u32;
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(buffer.as_mut_ptr()),
            )
        };
        if status != 0 {
            return None;
        }
        let mut items = Vec::with_capacity(count as usize);
        for item in buffer.iter().take(count as usize) {
            if item.szName.0.is_null() {
                continue;
            }
            let name = wide_ptr_to_string(item.szName);
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if value.is_finite() {
                items.push((name, value));
            }
        }
        Some(sum_gpu_usage(&items, pids))
    }
}

impl Drop for GpuMeter {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.query);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta_converts_to_cores() {
        assert_eq!(cpu_cores(1_000, 11_000, 10_000), Some(1.0));
        assert_eq!(cpu_cores(0, 20_000, 10_000), Some(2.0), "多进程累计时间");
        assert_eq!(cpu_cores(1_000, 1_000, 10_000), Some(0.0));
        assert_eq!(cpu_cores(0, 10_000, 0), None, "墙钟为 0");
        assert_eq!(cpu_cores(10_000, 9_000, 10_000), None, "计数回退");
    }

    #[test]
    fn bytes_convert_to_megabytes() {
        assert_eq!(mem_mb(0), 0.0);
        assert_eq!(mem_mb(1_048_576), 1.0);
        assert_eq!(mem_mb(512 * 1_048_576), 512.0);
    }

    #[test]
    fn gpu_instance_parsing() {
        assert_eq!(
            parse_gpu_instance("pid_1234_luid_0x00000000_0x00012345_phys_0_eng_0_engtype_3D"),
            Some((1234, true))
        );
        assert_eq!(
            parse_gpu_instance("pid_88_luid_0x0_0x1_phys_0_eng_0_engtype_VideoDecode"),
            Some((88, false))
        );
        assert_eq!(parse_gpu_instance("gpu_0"), None);
        assert_eq!(parse_gpu_instance("pid_abc_x"), None);
    }

    #[test]
    fn gpu_usage_filters_tree_and_3d_and_sums() {
        let items = vec![
            (
                "pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(),
                12.5,
            ),
            (
                "pid_20_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(),
                30.0,
            ),
            (
                "pid_10_luid_0x0_0x1_phys_0_eng_1_engtype_3D".to_string(),
                7.5,
            ),
            (
                "pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_Copy".to_string(),
                50.0,
            ),
            (
                "pid_99_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(),
                40.0,
            ),
        ];
        assert_eq!(sum_gpu_usage(&items, &[10, 20]), 50.0);
        assert_eq!(sum_gpu_usage(&items, &[99]), 40.0);
        assert_eq!(sum_gpu_usage(&items, &[55]), 0.0);
        assert_eq!(sum_gpu_usage(&[], &[10]), 0.0);
    }

    #[test]
    fn process_tree_sampler_includes_current_process_and_resets() {
        let me = std::process::id();
        let mut sampler = ProcessTreeSampler::new();
        let first = sampler.sample().expect("首次进程树采样");
        assert!(first.pids.contains(&me));
        assert!(first.private_working_set_bytes > 0);
        let cached = sampler.sample().expect("缓存 pid 采样");
        assert!(cached.pids.contains(&me));
        sampler.reset();
        let refreshed = sampler.sample().expect("重置后刷新采样");
        assert!(refreshed.pids.contains(&me));
    }
}
