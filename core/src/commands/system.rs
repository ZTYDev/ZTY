use serde::{Serialize, Deserialize};
use std::process::Command;
use std::sync::Mutex;
use sysinfo::System;
use tauri::command;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SystemInfo {
    pub os_name: String,
    pub os_version: String,
    pub kernel_version: String,
    pub hostname: String,
    pub cpu_brand: String,
    /// 物理核心数 (如 6 核 12 线程的 CPU 返回 6)
    pub cpu_physical_cores: usize,
    /// 逻辑核心数 (线程数)
    pub cpu_cores: usize,
    pub cpu_usage_percent: f32,
    pub total_memory: u64,
    pub available_memory: u64,
    pub used_memory: u64,
    pub memory_usage_percent: f64,
}

#[derive(Serialize, Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub memory_mb: u64,
    pub is_integrated: bool,
    pub is_old: bool,
    pub score: u32,
}

#[derive(Serialize, Debug, Clone)]
pub struct AutoMemoryConfig {
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub recommended_jvm_args: Vec<String>,
    pub use_software_opengl: bool,
}

#[derive(Serialize)]
pub struct CpuInfo {
    pub brand: String,
    pub core_count: usize,
    pub frequency: u64,
}

#[derive(Serialize)]
pub struct MemoryInfo {
    pub total: u64,
    pub available: u64,
    pub used: u64,
    pub usage_percent: f64,
}

/// Bug-062 修复: 使用持久的 System 实例来获取准确的 CPU 使用率.
/// sysinfo 的 cpu_usage() 返回自上次 refresh_cpu() 以来的使用率,
/// 因此需要保留 System 实例跨调用. 首次调用返回 0% (无历史数据),
/// 后续调用 (前端每 5 秒轮询) 将返回准确的使用率.
static CPU_SYS: once_cell::sync::Lazy<Mutex<System>> = once_cell::sync::Lazy::new(|| {
    let mut sys = System::new();
    // sysinfo 0.35 API: refresh_cpu → refresh_cpu_usage
    sys.refresh_cpu_usage();
    Mutex::new(sys)
});

/// 获取逻辑处理器 (线程) 总数.
///
/// sysinfo 0.35 在 Windows 上使用 `GetSystemInfo().dwNumberOfProcessors`,
/// 该值只包含**当前处理器组**的 CPU (Windows 单个处理器组最多 64 个逻辑处理器).
/// 96 线程 / 双路机器会被错误地报成 64 甚至更少, 这就是"部分用户核心数不对"的原因.
/// 改用 `GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)` 统计所有处理器组.
#[cfg(windows)]
fn logical_processor_count() -> Option<usize> {
    use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, ALL_PROCESSOR_GROUPS};
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
    (count > 0).then_some(count)
}

#[cfg(not(windows))]
fn logical_processor_count() -> Option<usize> {
    None
}

#[command]
pub fn get_system_info() -> SystemInfo {
    // 使用独立的 System 实例获取内存等即时信息
    let mut sys = System::new_all();
    sys.refresh_all();

    let total_memory = sys.total_memory();
    let available_memory = sys.available_memory();
    let used_memory = total_memory.saturating_sub(available_memory);
    let memory_usage_percent = if total_memory > 0 {
        (used_memory as f64 / total_memory as f64) * 100.0
    } else {
        0.0
    };

    // Bug-062: 从持久实例获取 CPU 使用率 (需要两次 refresh 之间的间隔)
    let cpu_usage_percent = {
        let mut cpu_sys = CPU_SYS.lock().expect("CPU_SYS 锁毒化");
        cpu_sys.refresh_cpu_usage();
        let cpus = cpu_sys.cpus();
        if cpus.is_empty() {
            0.0f32
        } else {
            let total: f32 = cpus.iter().map(|c| c.cpu_usage()).sum();
            total / cpus.len() as f32
        }
    };

    // sysinfo 的 cpus().len() 是逻辑核心 (线程) 数, 直接当"核心数"展示会让
    // 6核12线程的机器显示成 12 核. 优先取物理核心数, 取不到时回退到线程数.
    let logical_cores = logical_processor_count().unwrap_or_else(|| sys.cpus().len());
    // 注意: sysinfo 0.35 的 physical_core_count 是关联函数, 不是实例方法
    let physical_cores = System::physical_core_count()
        .filter(|count| *count > 0 && *count <= logical_cores)
        .unwrap_or(logical_cores);

    SystemInfo {
        os_name: System::name().unwrap_or_else(|| "Unknown".to_string()),
        os_version: System::os_version().unwrap_or_else(|| "Unknown".to_string()),
        kernel_version: System::kernel_version().unwrap_or_else(|| "Unknown".to_string()),
        hostname: System::host_name().unwrap_or_else(|| "Unknown".to_string()),
        cpu_brand: sys.cpus().first().map(|c| c.brand().to_string()).unwrap_or_else(|| "Unknown".to_string()),
        cpu_physical_cores: physical_cores,
        cpu_cores: logical_cores,
        cpu_usage_percent,
        total_memory,
        available_memory,
        used_memory,
        memory_usage_percent,
    }
}

/// 内存优化结果 (真实统计, 非展示动画)
#[derive(Serialize, Debug, Clone)]
pub struct MemoryOptimizeResult {
    /// 优化前启动器进程树占用 (MB)
    pub before_mb: u64,
    /// 优化后启动器进程树占用 (MB)
    pub after_mb: u64,
    /// 实际释放 (MB)
    pub freed_mb: u64,
    /// 成功收缩工作集的进程数
    pub optimized_processes: u32,
}

/// 收集启动器自身及其所有后代进程 (含 WebView2 渲染/GPU 等子进程)
#[cfg(windows)]
fn collect_process_tree(sys: &System) -> Vec<u32> {
    let self_pid = std::process::id();
    let mut pids = vec![self_pid];
    loop {
        let mut changed = false;
        for (pid, process) in sys.processes() {
            let pid = pid.as_u32();
            if pids.contains(&pid) {
                continue;
            }
            let is_child = process
                .parent()
                .map(|parent| pids.contains(&parent.as_u32()))
                .unwrap_or(false);
            if is_child {
                pids.push(pid);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    pids
}

/// 读取指定进程的物理工作集 (字节), 与任务管理器显示的口径一致
#[cfg(windows)]
fn process_working_set_bytes(pid: u32) -> u64 {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    unsafe {
        let (handle, need_close) = if pid == std::process::id() {
            (GetCurrentProcess(), false)
        } else {
            let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            if handle == 0 {
                return 0;
            }
            (handle, true)
        };
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let ok = K32GetProcessMemoryInfo(
            handle,
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        );
        if need_close {
            let _ = CloseHandle(handle);
        }
        if ok != 0 {
            counters.WorkingSetSize as u64
        } else {
            0
        }
    }
}

/// 统计指定进程集合的物理内存占用 (Windows 工作集)
#[cfg(windows)]
fn process_tree_memory(pids: &[u32]) -> u64 {
    pids.iter().map(|pid| process_working_set_bytes(*pid)).sum()
}

/// 真实释放启动器占用的物理内存 (Windows 工作集收缩)
///
/// 通过 `EmptyWorkingSet` 把启动器自身与 WebView2 子进程的空闲页交还系统,
/// 并用优化前后的真实占用差值作为"已释放"数值, 而非前端随机数模拟。
#[command]
pub async fn optimize_memory() -> Result<MemoryOptimizeResult, String> {
    #[cfg(windows)]
    {
        // 枚举进程与调用 Win32 API 都是阻塞操作, 放到阻塞线程池执行, 避免卡住主线程
        tokio::task::spawn_blocking(optimize_memory_blocking)
            .await
            .map_err(|e| format!("任务调度失败: {}", e))?
    }
    #[cfg(not(windows))]
    {
        Err("当前平台暂不支持内存优化".to_string())
    }
}

#[cfg(windows)]
fn optimize_memory_blocking() -> Result<MemoryOptimizeResult, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
    };

        let mut sys = System::new_all();
        sys.refresh_all();
        let pids = collect_process_tree(&sys);
        let before = process_tree_memory(&pids);

        let self_pid = std::process::id();
        let mut optimized: u32 = 0;
        // 先收缩子进程 (WebView2 渲染/GPU), 最后收缩自身,
        // 避免自身释放后又被渲染进程立即占用
        for pid in pids.iter().rev() {
            let ok = unsafe {
                if *pid == self_pid {
                    EmptyWorkingSet(GetCurrentProcess()) != 0
                } else {
                    let handle =
                        OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, *pid);
                    if handle == 0 {
                        tracing::debug!(
                            "[system] 内存优化: 无法打开进程 {} (错误码 {})",
                            pid,
                            std::io::Error::last_os_error()
                        );
                        false
                    } else {
                        let result = EmptyWorkingSet(handle) != 0;
                        let _ = CloseHandle(handle);
                        result
                    }
                }
            };
            if ok {
                optimized += 1;
            }
        }

        // 收缩完成后稍等片刻再统计, 确保系统已更新工作集计数
        std::thread::sleep(std::time::Duration::from_millis(120));
        let after = process_tree_memory(&pids);

        let before_mb = before / 1024 / 1024;
        let after_mb = after / 1024 / 1024;
        let freed_mb = before.saturating_sub(after) / 1024 / 1024;
        tracing::info!(
            "[system] 内存优化完成: 启动器进程树 {} MB → {} MB (释放 {} MB, 处理 {} 个进程)",
            before_mb,
            after_mb,
            freed_mb,
            optimized
        );

        Ok(MemoryOptimizeResult {
            before_mb,
            after_mb,
            freed_mb,
            optimized_processes: optimized,
        })
}

fn detect_gpus_windows() -> Vec<GpuInfo> {
    // 优先尝试 wmic (更广泛兼容)
    let wmic_output = Command::new("wmic")
        .args(&["path", "Win32_VideoController", "get", "Name,AdapterRAM"])
        .output();

    if let Ok(output) = wmic_output {
        if let Ok(text) = String::from_utf8(output.stdout) {
            let parsed = parse_wmic_gpu(&text);
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }

    // 备用：使用 PowerShell Get-CimInstance
    let ps_output = Command::new("powershell")
        .args(&[
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_VideoController | Select-Object Name,AdapterRAM | Format-List"
        ])
        .output();

    if let Ok(output) = ps_output {
        if let Ok(text) = String::from_utf8(output.stdout) {
            let parsed = parse_ps_gpu(&text);
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }

    Vec::new()
}

fn parse_wmic_gpu(text: &str) -> Vec<GpuInfo> {
    let mut result: Vec<GpuInfo> = Vec::new();
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();

    if lines.len() <= 1 {
        return result;
    }

    // 第一行是标题行 "Name  AdapterRAM"
    let header = lines.remove(0);
    // 查找字段分隔位置（AdapterRAM 在 wmic 中是第二个字段，通常在 Name 后）
    let ram_start = header.find("AdapterRAM").unwrap_or(header.len());

    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let name_part = line.get(..ram_start).unwrap_or(line).trim().to_string();
        let ram_part = line.get(ram_start..).unwrap_or("").trim().to_string();

        let memory_bytes: u64 = ram_part.parse().unwrap_or(0);
        let memory_mb = memory_bytes / (1024 * 1024);

        let gpu = build_gpu_info(&name_part, memory_mb);
        result.push(gpu);
    }
    result
}

fn parse_ps_gpu(text: &str) -> Vec<GpuInfo> {
    let mut result: Vec<GpuInfo> = Vec::new();
    let blocks: Vec<&str> = text.split("\r\n\r\n").collect();

    for block in blocks {
        let mut name = String::new();
        let mut memory_mb: u64 = 0;

        for line in block.lines() {
            let line = line.trim();
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim().to_lowercase();
                let value = value.trim();
                if key == "name" {
                    name = value.to_string();
                } else if key == "adapterram" {
                    if let Ok(v) = value.parse::<u64>() {
                        memory_mb = v / (1024 * 1024);
                    }
                }
            }
        }

        if !name.is_empty() {
            result.push(build_gpu_info(&name, memory_mb));
        }
    }
    result
}

fn build_gpu_info(name: &str, memory_mb: u64) -> GpuInfo {
    let name_lower = name.to_lowercase();

    // 检测集成显卡
    let is_integrated = name_lower.contains("intel(r) hd")
        || name_lower.contains("intel uhd")
        || name_lower.contains("intel(r) uhd")
        || name_lower.contains("iris(tm)")
        || name_lower.contains("radeon vega")
        || name_lower.contains("vega 3")
        || name_lower.contains("vega 6")
        || name_lower.contains("vega 7")
        || name_lower.contains("vega 8")
        || name_lower.contains("radeon rx vega")
        || name_lower.contains("integrated");

    // 老显卡判断（根据名字特征 + 显存大小 + 发布年份特征）
    let has_old_name = name_lower.contains("hd 4000")
        || name_lower.contains("hd 3000")
        || name_lower.contains("hd 2000")
        || name_lower.contains("hd 2500")
        || name_lower.contains("hd 4600")
        || name_lower.contains("hd 4400")
        || name_lower.contains("hd 5000")
        || name_lower.contains("hd 5500")
        || name_lower.contains("hd 5300")
        || name_lower.contains("hd 6000")
        || name_lower.contains("hd 620")
        || name_lower.contains("hd 520")
        || name_lower.contains("hd 530")
        || name_lower.contains("hd 615")
        || name_lower.contains("hd 630")
        || name_lower.contains("nvs")
        || name_lower.contains("quadro nvs")
        || name_lower.contains("geforce 9")
        || name_lower.contains("geforce gt 7")
        || name_lower.contains("geforce gt 6")
        || name_lower.contains("geforce gtx 6")
        || name_lower.contains("geforce gtx 7")
        || name_lower.contains("radeon hd ")
        || name_lower.contains("radeon r5")
        || name_lower.contains("radeon r7")
        || name_lower.contains("firepro")
        || name_lower.contains("geforce mx110")
        || name_lower.contains("geforce mx130")
        || name_lower.contains("geforce mx150")
        || name_lower.contains("geforce 820m")
        || name_lower.contains("geforce 830m")
        || name_lower.contains("geforce 840m")
        || name_lower.contains("geforce 920m")
        || name_lower.contains("geforce 930m")
        || name_lower.contains("geforce 940m");

    let small_memory = memory_mb > 0 && memory_mb <= 2048;

    let is_old = has_old_name || (is_integrated && small_memory) || (memory_mb > 0 && memory_mb <= 1024);

    // 评分（1-100），用于判断性能等级
    let mut score: u32 = if is_old {
        30
    } else if is_integrated {
        55
    } else {
        85
    };
    if memory_mb >= 8192 {
        score = score.saturating_add(10);
    } else if memory_mb >= 4096 {
        score = score.saturating_add(5);
    } else if memory_mb <= 1024 && memory_mb > 0 {
        score = score.saturating_sub(20);
    }
    if score > 100 {
        score = 100;
    }

    // 从名字中提取供应商
    let vendor = if name_lower.contains("nvidia") || name_lower.contains("geforce") || name_lower.contains("quadro") {
        "NVIDIA".to_string()
    } else if name_lower.contains("amd") || name_lower.contains("radeon") || name_lower.contains("firepro") {
        "AMD".to_string()
    } else if name_lower.contains("intel") {
        "Intel".to_string()
    } else {
        "Unknown".to_string()
    };

    GpuInfo {
        name: name.to_string(),
        vendor,
        memory_mb,
        is_integrated,
        is_old,
        score,
    }
}

#[command]
pub fn get_gpu_info() -> Vec<GpuInfo> {
    if cfg!(target_os = "windows") {
        detect_gpus_windows()
    } else if cfg!(target_os = "linux") {
        // Bug-068 修复: Linux GPU 检测, 通过 lspci 解析 VGA/3D 控制器
        detect_gpus_linux()
    } else if cfg!(target_os = "macos") {
        // Bug-068 修复: macOS GPU 检测, 通过 system_profiler 解析 Metal 加速器
        detect_gpus_macos()
    } else {
        Vec::new()
    }
}

/// Bug-068 修复: Linux GPU 检测
/// 使用 lspci 解析 VGA compatible controller 和 3D controller 条目.
/// 显存通过 /sys/class/drm/card*/device/mem_info_vram_total 读取 (amdgpu),
/// 或 lspci 输出中的信息推断 (NVIDIA/Intel 集成显卡无独立显存).
fn detect_gpus_linux() -> Vec<GpuInfo> {
    let lspci_output = Command::new("lspci")
        .arg("-nn")
        .output();

    let mut gpus = Vec::new();

    if let Ok(output) = lspci_output {
        if let Ok(text) = String::from_utf8(output.stdout) {
            for line in text.lines() {
                let lower = line.to_lowercase();
                if lower.contains("vga compatible controller") || lower.contains("3d controller") || lower.contains("display controller") {
                    // lspci 行格式: "00:02.0 VGA compatible controller [0300]: Intel Corporation Device [8086:9a49]"
                    // 提取冒号后的设备描述
                    // S-02 修复: 移除多余的 & 符号 (&desc_start + 3 → desc_start + 3)
                    if let Some(desc_start) = line.find("]: ") {
                        let desc = desc_start + 3;
                        let name = line[desc..].trim().to_string();
                        let is_integrated = lower.contains("intel") && !lower.contains("nvidia") && !lower.contains("amd") && !lower.contains("radeon");
                        let is_old = false; // 无法从 lspci 可靠判定, 默认 false
                        let memory_mb = guess_gpu_memory_mb(&name, is_integrated);
                        let score = compute_gpu_score(&name, memory_mb, is_integrated, is_old);
                        gpus.push(GpuInfo {
                            name,
                            vendor: if lower.contains("nvidia") { "NVIDIA".to_string() }
                                else if lower.contains("amd") || lower.contains("radeon") { "AMD".to_string() }
                                else if lower.contains("intel") { "Intel".to_string() }
                                else { "Unknown".to_string() },
                            memory_mb,
                            is_integrated,
                            is_old,
                            score,
                        });
                    }
                }
            }
        }
    }

    gpus
}

/// S-15 修复: macOS GPU 检测
/// 使用 system_profiler SPDisplaysDataType -json + serde_json 正规解析,
/// 替代脆弱的字符串查找方式.
fn detect_gpus_macos() -> Vec<GpuInfo> {
    let output = Command::new("system_profiler")
        .args(&["SPDisplaysDataType", "-json"])
        .output();

    let mut gpus = Vec::new();

    if let Ok(output) = output {
        if let Ok(text) = String::from_utf8(output.stdout) {
            // 使用 serde_json 正规解析, 所有字段可选以适配不同 macOS 版本输出差异
            let data: SPDisplaysOutput = match serde_json::from_str(&text) {
                Ok(d) => d,
                Err(e) => {
                    tracing::warn!("S-15: 解析 system_profiler JSON 失败: {}", e);
                    return gpus;
                }
            };

            for item in data.data_type {
                // sppci_model 是 GPU 模型名称 (如 "Apple M1", "Intel Iris Plus Graphics 645")
                // 若 sppci_model 为 None, 回退到 _name (但其值通常是 "spdisplays_display" 类型标识)
                let model = item.model
                    .or(item.name)
                    .unwrap_or_else(|| "Unknown GPU".to_string());
                // 如果 model 回退到了 _name 的值 "spdisplays_display" (类型标识, 非真实 GPU 名称), 跳过
                if model == "spdisplays_display" || model.is_empty() {
                    continue;
                }

                let memory_mb = item.vram
                    .as_deref()
                    .map(|v| parse_macos_vram(v))
                    .unwrap_or(0);

                // 从 vendor 字段或 model 名称推导厂商
                let vendor_raw = item.vendor.unwrap_or_default();
                let vendor = map_macos_vendor(&vendor_raw, &model);

                let is_integrated = vendor == "Intel"
                    || model.to_lowercase().contains("iris")
                    || model.to_lowercase().contains("apple m")
                    || model.to_lowercase().contains("apple graphics");

                let score = compute_gpu_score(&model, memory_mb, is_integrated, false);
                gpus.push(GpuInfo {
                    name: model,
                    vendor,
                    memory_mb,
                    is_integrated,
                    is_old: false,
                    score,
                });
            }
        }
    }

    gpus
}

/// S-15: system_profiler JSON 输出的反序列化结构
#[derive(Debug, serde::Deserialize)]
struct SPDisplaysOutput {
    #[serde(rename = "SPDisplaysDataType", default)]
    data_type: Vec<SPDisplayItem>,
}

/// S-15: 单个 GPU 条目, 所有字段可选以适配不同 macOS 版本
#[derive(Debug, serde::Deserialize)]
struct SPDisplayItem {
    #[serde(rename = "sppci_model", default)]
    model: Option<String>,
    #[serde(rename = "_name", default)]
    name: Option<String>,
    #[serde(rename = "spdisplays_vram", default)]
    vram: Option<String>,
    #[serde(rename = "spdisplays_vendor", default)]
    vendor: Option<String>,
}

/// S-15: 将 system_profiler 的 vendor 标识映射为标准厂商名称
/// system_profiler 输出如 "sppci_vendor_apple", "sppci_vendor_intel" 等
fn map_macos_vendor(vendor_raw: &str, model: &str) -> String {
    let lower = vendor_raw.to_lowercase();
    if lower.contains("apple") {
        return "Apple".to_string();
    }
    if lower.contains("intel") {
        return "Intel".to_string();
    }
    if lower.contains("amd") || lower.contains("radeon") {
        return "AMD".to_string();
    }
    if lower.contains("nvidia") {
        return "NVIDIA".to_string();
    }
    // 从 model 名称推断
    let model_lower = model.to_lowercase();
    if model_lower.contains("apple") {
        "Apple".to_string()
    } else if model_lower.contains("intel") || model_lower.contains("iris") {
        "Intel".to_string()
    } else if model_lower.contains("amd") || model_lower.contains("radeon") {
        "AMD".to_string()
    } else if model_lower.contains("nvidia") || model_lower.contains("geforce") {
        "NVIDIA".to_string()
    } else {
        "Unknown".to_string()
    }
}

/// 根据 GPU 名称和类型推断显存大小 (MB)
fn guess_gpu_memory_mb(name: &str, is_integrated: bool) -> u64 {
    if is_integrated {
        // 集成显卡共享系统内存, 返回 0 表示无独立显存
        return 0;
    }
    let lower = name.to_lowercase();
    // 常见 NVIDIA 显存推断
    if lower.contains("rtx 4090") || lower.contains("rtx 4080") { return 24576; }
    if lower.contains("rtx 4070 ti") { return 16384; }
    if lower.contains("rtx 4070") { return 12288; }
    if lower.contains("rtx 4060 ti") { return 8192; }
    if lower.contains("rtx 4060") || lower.contains("rtx 3070") || lower.contains("rtx 3060 ti") { return 8192; }
    if lower.contains("rtx 3080") || lower.contains("rtx 3090") { return 10240; }
    if lower.contains("rtx 3060") || lower.contains("rtx 3050") { return 8192; }
    if lower.contains("rtx 2080 ti") { return 11264; }
    if lower.contains("rtx 2080") || lower.contains("rtx 2070") { return 8192; }
    if lower.contains("rtx 2060") || lower.contains("gtx 1660") { return 6144; }
    if lower.contains("gtx 1080 ti") { return 11264; }
    if lower.contains("gtx 1080") || lower.contains("gtx 1070") { return 8192; }
    if lower.contains("gtx 1060") { return 6144; }
    if lower.contains("gtx 1050 ti") { return 4096; }
    if lower.contains("gtx 1050") { return 2048; }
    // AMD 显存推断
    if lower.contains("rx 7900") { return 24576; }
    if lower.contains("rx 6900") || lower.contains("rx 6800") { return 16384; }
    if lower.contains("rx 6700") { return 12288; }
    if lower.contains("rx 6600") { return 8192; }
    if lower.contains("rx 5700") || lower.contains("rx 5600") { return 8192; }
    if lower.contains("rx 590") || lower.contains("rx 580") { return 8192; }
    if lower.contains("rx 570") { return 8192; }
    if lower.contains("rx 560") { return 4096; }
    // 默认 4GB
    4096
}

/// 解析 macOS VRAM 字符串 (如 "8 GB" 或 "8192 MB")
fn parse_macos_vram(vram: &str) -> u64 {
    if vram.is_empty() {
        return 0;
    }
    let lower = vram.to_lowercase();
    if let Some(gb_idx) = lower.find("gb") {
        if let Ok(gb) = vram[..gb_idx].trim().parse::<u64>() {
            return gb * 1024;
        }
    }
    if let Some(mb_idx) = lower.find("mb") {
        if let Ok(mb) = vram[..mb_idx].trim().parse::<u64>() {
            return mb;
        }
    }
    0
}

/// 根据 GPU 名称/显存/类型计算性能评分 (0-10000)
fn compute_gpu_score(name: &str, memory_mb: u64, is_integrated: bool, is_old: bool) -> u32 {
    if is_old {
        return 500;
    }
    if is_integrated {
        return 1000;
    }
    let lower = name.to_lowercase();
    let mut base_score: u32 = 4000; // 默认中端
    // NVIDIA RTX 40 系列
    if lower.contains("rtx 4090") { base_score = 9500; }
    else if lower.contains("rtx 4080") { base_score = 8500; }
    else if lower.contains("rtx 4070 ti") { base_score = 7500; }
    else if lower.contains("rtx 4070") { base_score = 6500; }
    else if lower.contains("rtx 4060") { base_score = 5000; }
    // NVIDIA RTX 30 系列
    else if lower.contains("rtx 3090") { base_score = 8500; }
    else if lower.contains("rtx 3080") { base_score = 7500; }
    else if lower.contains("rtx 3070") { base_score = 6000; }
    else if lower.contains("rtx 3060") { base_score = 5000; }
    else if lower.contains("rtx 3050") { base_score = 3500; }
    // NVIDIA RTX 20 系列
    else if lower.contains("rtx 2080 ti") { base_score = 6500; }
    else if lower.contains("rtx 2080") { base_score = 5500; }
    else if lower.contains("rtx 2070") { base_score = 4500; }
    else if lower.contains("rtx 2060") { base_score = 4000; }
    // NVIDIA GTX 10 系列
    else if lower.contains("gtx 1080 ti") { base_score = 5500; }
    else if lower.contains("gtx 1080") { base_score = 5000; }
    else if lower.contains("gtx 1070") { base_score = 4500; }
    else if lower.contains("gtx 1060") { base_score = 3500; }
    else if lower.contains("gtx 1050") { base_score = 2000; }
    // AMD RX 6000/7000
    else if lower.contains("rx 7900") { base_score = 9000; }
    else if lower.contains("rx 6900") { base_score = 8000; }
    else if lower.contains("rx 6800") { base_score = 7000; }
    else if lower.contains("rx 6700") { base_score = 5500; }
    else if lower.contains("rx 6600") { base_score = 4500; }
    // AMD RX 5000
    else if lower.contains("rx 5700") { base_score = 5000; }
    else if lower.contains("rx 5600") { base_score = 4000; }
    // AMD RX 500
    else if lower.contains("rx 590") || lower.contains("rx 580") { base_score = 3500; }
    else if lower.contains("rx 570") { base_score = 3000; }
    else if lower.contains("rx 560") { base_score = 2000; }

    // 显存加成
    if memory_mb >= 16384 { base_score += 500; }
    else if memory_mb >= 8192 { base_score += 200; }
    else if memory_mb >= 4096 { base_score += 100; }

    base_score
}

fn check_gpu_needs_software_opengl(gpus: &[GpuInfo]) -> bool {
    if gpus.is_empty() {
        // 检测不到 GPU，可能是老机器/无驱动，保守启用
        return true;
    }

    for gpu in gpus {
        if gpu.is_old {
            return true;
        }
        if gpu.memory_mb > 0 && gpu.memory_mb <= 1024 {
            return true;
        }
        // Intel HD / UHD 系列集成显卡，显存通常较小
        if gpu.is_integrated && gpu.memory_mb > 0 && gpu.memory_mb <= 2048 {
            return true;
        }
    }
    false
}

#[command]
pub fn get_auto_memory_config() -> AutoMemoryConfig {
    let mut sys = System::new_all();
    sys.refresh_all();

    // S-03 修复: sysinfo 0.30+ 的 total_memory() 返回字节, 而非 KB
    // 旧代码按 KB 处理导致 total_gb 被高估 1024 倍 (8GB 机器被误判为 8192GB)
    let total_bytes = sys.total_memory(); // 字节
    let total_gb = (total_bytes as f64) / (1024.0 * 1024.0 * 1024.0); // 字节 -> GB

    // 根据系统总内存自动分配
    let (min_mem, max_mem) = if total_gb >= 32.0 {
        (4096u32, 16384u32)
    } else if total_gb >= 16.0 {
        (2048u32, 8192u32)
    } else if total_gb >= 8.0 {
        (1024u32, 4096u32)
    } else if total_gb >= 4.0 {
        (512u32, 2048u32)
    } else {
        (256u32, 1536u32)
    };

    // S-18 修复: 跨平台 GPU 检测, 复用 Linux/macOS 已有实现
    let gpus = if cfg!(target_os = "windows") {
        detect_gpus_windows()
    } else if cfg!(target_os = "linux") {
        detect_gpus_linux()
    } else if cfg!(target_os = "macos") {
        detect_gpus_macos()
    } else {
        Vec::new()
    };
    let use_software_opengl = check_gpu_needs_software_opengl(&gpus);

    // 额外推荐的 JVM 参数
    let mut recommended_jvm_args: Vec<String> = Vec::new();

    recommended_jvm_args.push("-XX:+UseG1GC".to_string());
    recommended_jvm_args.push("-XX:+ParallelRefProcEnabled".to_string());
    recommended_jvm_args.push("-XX:MaxGCPauseMillis=200".to_string());
    recommended_jvm_args.push("-XX:+UnlockExperimentalVMOptions".to_string());
    recommended_jvm_args.push("-XX:+DisableExplicitGC".to_string());
    recommended_jvm_args.push("-XX:+AlwaysPreTouch".to_string());

    // 根据内存大小调整 G1 GC 区域大小
    if total_gb >= 16.0 {
        recommended_jvm_args.push("-XX:G1NewSizePercent=20".to_string());
        recommended_jvm_args.push("-XX:G1ReservePercent=20".to_string());
        recommended_jvm_args.push("-XX:G1HeapRegionSize=32M".to_string());
    } else if total_gb >= 8.0 {
        recommended_jvm_args.push("-XX:G1NewSizePercent=20".to_string());
        recommended_jvm_args.push("-XX:G1ReservePercent=20".to_string());
        recommended_jvm_args.push("-XX:G1HeapRegionSize=16M".to_string());
    } else {
        recommended_jvm_args.push("-XX:G1NewSizePercent=30".to_string());
        recommended_jvm_args.push("-XX:G1ReservePercent=20".to_string());
    }

    AutoMemoryConfig {
        min_memory_mb: min_mem,
        max_memory_mb: max_mem,
        recommended_jvm_args,
        use_software_opengl,
    }
}

#[command]
pub fn get_cpu_info() -> CpuInfo {
    let sys = System::new_all();
    let cpus = sys.cpus();

    CpuInfo {
        brand: cpus.first().map(|c| c.brand().to_string()).unwrap_or_else(|| "Unknown".to_string()),
        core_count: cpus.len(),
        frequency: cpus.first().map(|c| c.frequency()).unwrap_or(0),
    }
}

#[command]
pub fn get_memory_info() -> MemoryInfo {
    let sys = System::new_all();
    let total = sys.total_memory();
    let available = sys.available_memory();
    let used = total.saturating_sub(available);
    let usage_percent = if total > 0 {
        (used as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    MemoryInfo {
        total,
        available,
        used,
        usage_percent,
    }
}

#[command]
pub fn get_hostname() -> String {
    System::host_name().unwrap_or_else(|| "Unknown".to_string())
}

#[command]
pub fn get_platform() -> String {
    std::env::consts::OS.to_string()
}

#[command]
pub fn get_architecture() -> String {
    std::env::consts::ARCH.to_string()
}
