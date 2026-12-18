use crate::domain::entities::{
    AppSettings, DiskInfo, HardwareInfo, HardwareTier, NetworkAdapterInfo, ProcessInfo,
    StorageKind, TemperatureInfo,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Components, Disks, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone)]
struct GpuState {
    name: String,
    vram_total_gb: f64,
    vram_used_gb: f64,
    vram_used_percent: f32,
    last_checked: Option<Instant>,
    probing: bool,
}

impl Default for GpuState {
    fn default() -> Self {
        Self {
            name: "Встроенный / Не определён".to_owned(),
            vram_total_gb: 0.0,
            vram_used_gb: 0.0,
            vram_used_percent: 0.0,
            last_checked: None,
            probing: false,
        }
    }
}

#[derive(Default)]
struct WorkerSignal {
    fast: bool,
    full: bool,
    shutdown: bool,
}

/// Collects live CPU (aggregate + per-core), RAM, GPU, OS, Disks, Networks, Processes, and Temperatures
/// on a dedicated background thread so UI interactions never block.
pub struct HardwareMonitor {
    signal: Arc<(Mutex<WorkerSignal>, Condvar)>,
    latest: Arc<Mutex<HardwareInfo>>,
    version: Arc<AtomicU64>,
    full_in_progress: Arc<AtomicBool>,
}

impl Default for HardwareMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HardwareMonitor {
    fn drop(&mut self) {
        if let Ok(mut sig) = self.signal.0.lock() {
            sig.shutdown = true;
            self.signal.1.notify_one();
        }
    }
}

impl HardwareMonitor {
    #[must_use]
    pub fn new() -> Self {
        // Fast startup snapshot on the calling thread: CPU, RAM, and disks only.
        // Heavy enumerations (all processes, thermal sensors, networks) run in the background thread.
        let mut sys = System::new();
        sys.refresh_cpu_all();
        sys.refresh_memory();
        let mut disks = Disks::new_with_refreshed_list();
        let gpu = Arc::new(Mutex::new(GpuState::default()));
        spawn_gpu_probe(Arc::clone(&gpu));
        let disk_buses = Arc::new(Mutex::new(HashMap::new()));
        spawn_disk_bus_probe(Arc::clone(&disk_buses));

        let initial_hw = build_snapshot(&sys, &disks, None, None, &gpu, &disk_buses, None);
        let latest = Arc::new(Mutex::new(initial_hw));
        let version = Arc::new(AtomicU64::new(1));
        let full_in_progress = Arc::new(AtomicBool::new(true));
        let signal = Arc::new((
            Mutex::new(WorkerSignal {
                fast: false,
                full: true, // Warm up networks, processes, and temperatures right after startup.
                shutdown: false,
            }),
            Condvar::new(),
        ));

        let bg_signal = Arc::clone(&signal);
        let bg_latest = Arc::clone(&latest);
        let bg_version = Arc::clone(&version);
        let bg_full_flag = Arc::clone(&full_in_progress);
        let bg_gpu = Arc::clone(&gpu);
        let bg_buses = Arc::clone(&disk_buses);

        let _ = std::thread::Builder::new()
            .name("hw-monitor".to_owned())
            .spawn(move || {
                let mut networks = Networks::new_with_refreshed_list();
                let mut components = Components::new_with_refreshed_list();
                let pid = Pid::from_u32(std::process::id());

                loop {
                    let do_full = {
                        let (lock, cvar) = &*bg_signal;
                        let Ok(mut sig) = lock.lock() else {
                            break;
                        };
                        while !sig.fast && !sig.full && !sig.shutdown {
                            let Ok(guard) = cvar.wait(sig) else {
                                return;
                            };
                            sig = guard;
                        }
                        if sig.shutdown {
                            break;
                        }
                        let full = sig.full;
                        sig.fast = false;
                        sig.full = false;
                        full
                    };

                    if do_full {
                        sys.refresh_all();
                        disks.refresh(true);
                        networks.refresh(true);
                        components.refresh(true);
                        maybe_refresh_gpu(&bg_gpu, Duration::from_secs(2));
                        let snap = build_snapshot(
                            &sys,
                            &disks,
                            Some(&networks),
                            Some(&components),
                            &bg_gpu,
                            &bg_buses,
                            None,
                        );
                        if let Ok(mut guard) = bg_latest.lock() {
                            *guard = snap;
                        }
                        bg_full_flag.store(false, Ordering::Release);
                    } else {
                        sys.refresh_cpu_usage();
                        sys.refresh_memory();
                        disks.refresh(true);
                        sys.refresh_processes_specifics(
                            ProcessesToUpdate::Some(&[pid]),
                            true,
                            ProcessRefreshKind::nothing().with_memory(),
                        );
                        maybe_refresh_gpu(&bg_gpu, Duration::from_secs(6));
                        let prev = bg_latest.lock().ok().map(|g| g.clone());
                        let snap = build_snapshot(
                            &sys,
                            &disks,
                            None,
                            None,
                            &bg_gpu,
                            &bg_buses,
                            prev.as_ref(),
                        );
                        if let Ok(mut guard) = bg_latest.lock() {
                            *guard = snap;
                        }
                    }

                    bg_version.fetch_add(1, Ordering::Release);
                }
            });

        Self {
            signal,
            latest,
            version,
            full_in_progress,
        }
    }

    /// Returns the most recent cached hardware snapshot immediately without blocking.
    #[must_use]
    pub fn latest_snapshot(&self) -> HardwareInfo {
        self.latest
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Returns `Some(HardwareInfo)` only if the background thread produced a newer snapshot.
    pub fn poll_if_updated(&self, last_version: &mut u64) -> Option<HardwareInfo> {
        let cur = self.version.load(Ordering::Acquire);
        if cur == *last_version {
            return None;
        }
        let snap = self.latest.lock().ok().map(|g| g.clone())?;
        *last_version = cur;
        Some(snap)
    }

    /// Schedules a lightweight background refresh (CPU, RAM, disks, current process) without blocking.
    pub fn request_fast_refresh(&self) {
        if let Ok(mut sig) = self.signal.0.lock() {
            sig.fast = true;
            self.signal.1.notify_one();
        }
    }

    /// Schedules a full background refresh (all processes, networks, thermal sensors, GPU) without blocking.
    pub fn request_full_refresh(&self) {
        self.full_in_progress.store(true, Ordering::Release);
        if let Ok(mut sig) = self.signal.0.lock() {
            sig.full = true;
            self.signal.1.notify_one();
        }
    }

    /// Returns `true` while a full background hardware scan is running.
    #[must_use]
    pub fn is_full_refreshing(&self) -> bool {
        self.full_in_progress.load(Ordering::Acquire)
    }
}

fn maybe_refresh_gpu(gpu: &Arc<Mutex<GpuState>>, min_interval: Duration) {
    let should_probe = gpu.lock().is_ok_and(|mut g| {
        if g.probing {
            return false;
        }
        let due = g.last_checked.is_none_or(|t| t.elapsed() >= min_interval);
        if due {
            g.probing = true;
        }
        due
    });
    if should_probe {
        spawn_gpu_probe(Arc::clone(gpu));
    }
}

fn build_snapshot(
    sys: &System,
    disks_list: &Disks,
    networks_opt: Option<&Networks>,
    components_opt: Option<&Components>,
    gpu: &Arc<Mutex<GpuState>>,
    disk_buses: &Arc<Mutex<HashMap<String, StorageKind>>>,
    prev_heavy: Option<&HardwareInfo>,
) -> HardwareInfo {
    let cpus = sys.cpus();
    let logical_cores = cpus.len().max(1);
    let physical_cores = sys
        .physical_core_count()
        .unwrap_or(logical_cores / 2)
        .max(1);
    let cpu_brand = cpus
        .first()
        .map(|c| c.brand().trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Неизвестный процессор".to_owned());
    let cpu_freq_mhz = cpus.first().map_or(0, sysinfo::Cpu::frequency);
    let cpu_usage_percent = sys.global_cpu_usage();
    let per_core_usage = cpus.iter().map(sysinfo::Cpu::cpu_usage).collect();

    let bytes_per_gb = 1024_f64 * 1024_f64 * 1024_f64;
    let bytes_per_mb = 1024_f64 * 1024_f64;
    let ram_total_gb = sys.total_memory() as f64 / bytes_per_gb;
    let ram_used_gb = sys.used_memory() as f64 / bytes_per_gb;
    let ram_available_gb = sys.available_memory() as f64 / bytes_per_gb;
    let ram_used_percent = if ram_total_gb > 0.0 {
        ((ram_used_gb / ram_total_gb) * 100.0) as f32
    } else {
        0.0
    };

    let bus_map = disk_buses
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let disks: Vec<DiskInfo> = disks_list
        .list()
        .iter()
        .map(|d| {
            let total_b = d.total_space() as f64;
            let avail_b = d.available_space() as f64;
            let used_b = (total_b - avail_b).max(0.0);
            let used_percent = if total_b > 0.0 {
                ((used_b / total_b) * 100.0) as f32
            } else {
                0.0
            };
            let mount = d.mount_point().to_string_lossy().into_owned();
            let mount_key = mount.trim_end_matches('\\').to_ascii_uppercase();
            let storage_kind = if let Some(&probed) = bus_map.get(&mount_key) {
                probed
            } else if d.is_removable() {
                StorageKind::Usb
            } else {
                match d.kind() {
                    sysinfo::DiskKind::SSD => StorageKind::SataSsd,
                    sysinfo::DiskKind::HDD => StorageKind::Hdd,
                    _ => StorageKind::Hdd,
                }
            };
            let disk_kind = storage_kind.label().to_owned();
            DiskInfo {
                mount_point: mount,
                label: d.name().to_string_lossy().into_owned(),
                fs_type: d.file_system().to_string_lossy().into_owned(),
                disk_kind,
                storage_kind,
                total_gb: total_b / bytes_per_gb,
                used_gb: used_b / bytes_per_gb,
                free_gb: avail_b / bytes_per_gb,
                used_percent,
                is_removable: d.is_removable(),
            }
        })
        .collect();

    let has_ssd = disks.iter().any(|d| d.disk_kind.contains("SSD"));
    let gpu_snap = gpu.lock().map(|g| g.clone()).unwrap_or_default();
    let tier = classify_hardware_tier(
        logical_cores,
        ram_total_gb,
        has_ssd,
        gpu_snap.vram_total_gb,
    );
    let (recommended_threads, recommended_buffer_kb) =
        recommended_tuning_for(tier, logical_cores, ram_total_gb, has_ssd);

    let networks = if let Some(nets) = networks_opt {
        nets.list()
            .iter()
            .map(|(name, data)| NetworkAdapterInfo {
                name: name.clone(),
                mac_address: data.mac_address().to_string(),
                received_mb: data.total_received() as f64 / bytes_per_mb,
                transmitted_mb: data.total_transmitted() as f64 / bytes_per_mb,
            })
            .collect()
    } else {
        prev_heavy.map(|p| p.networks.clone()).unwrap_or_default()
    };

    let top_processes = if networks_opt.is_some() {
        let mut procs: Vec<ProcessInfo> = sys
            .processes()
            .iter()
            .map(|(pid, p)| ProcessInfo {
                pid: pid.as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                cpu_usage: p.cpu_usage(),
                memory_mb: p.memory() as f64 / bytes_per_mb,
                status: format!("{:?}", p.status()),
            })
            .collect();
        procs.sort_by(|a, b| {
            b.memory_mb
                .total_cmp(&a.memory_mb)
                .then_with(|| b.cpu_usage.total_cmp(&a.cpu_usage))
        });
        procs.truncate(20);
        procs
    } else {
        prev_heavy.map(|p| p.top_processes.clone()).unwrap_or_default()
    };

    let temperatures = if let Some(comps) = components_opt {
        comps
            .list()
            .iter()
            .filter_map(|c| {
                c.temperature().map(|t| TemperatureInfo {
                    label: c.label().to_owned(),
                    temp_c: t,
                    max_c: c.max(),
                })
            })
            .collect()
    } else {
        prev_heavy.map(|p| p.temperatures.clone()).unwrap_or_default()
    };

    let pid = Pid::from_u32(std::process::id());
    let process_memory_mb = sys
        .process(pid)
        .map_or(0.0, |p| p.memory() as f64 / bytes_per_mb);

    HardwareInfo {
        tier,
        cpu_brand,
        cpu_arch: std::env::consts::ARCH.to_owned(),
        physical_cores,
        logical_cores,
        cpu_freq_mhz,
        cpu_usage_percent,
        per_core_usage,
        recommended_threads,
        ram_total_gb,
        ram_used_gb,
        ram_available_gb,
        ram_used_percent,
        recommended_buffer_kb,
        gpu_name: gpu_snap.name,
        gpu_vram_total_gb: gpu_snap.vram_total_gb,
        gpu_vram_used_gb: gpu_snap.vram_used_gb,
        gpu_vram_used_percent: gpu_snap.vram_used_percent,
        os_name: System::name().unwrap_or_else(|| std::env::consts::OS.to_owned()),
        os_version: System::os_version().unwrap_or_default(),
        host_name: System::host_name().unwrap_or_default(),
        disks,
        networks,
        top_processes,
        temperatures,
        process_memory_mb,
    }
}

/// Classifies the PC into Weak / Standard / Powerful tier (Point 5).
#[must_use]
pub fn classify_hardware_tier(
    logical_cores: usize,
    ram_total_gb: f64,
    has_ssd: bool,
    gpu_vram_total_gb: f64,
) -> HardwareTier {
    if logical_cores < 4 || ram_total_gb < 7.5 {
        HardwareTier::Weak
    } else if logical_cores >= 12
        && ram_total_gb >= 15.5
        && (has_ssd || gpu_vram_total_gb >= 4.0)
    {
        HardwareTier::Powerful
    } else {
        HardwareTier::Standard
    }
}

/// Computes `(recommended_threads, recommended_buffer_kb)` tailored to `HardwareTier`.
#[must_use]
pub fn recommended_tuning_for(
    tier: HardwareTier,
    logical_cores: usize,
    ram_total_gb: f64,
    has_ssd: bool,
) -> (usize, usize) {
    match tier {
        HardwareTier::Weak => ((logical_cores / 2).clamp(2, 4), 64),
        HardwareTier::Standard => {
            let threads = if has_ssd {
                (logical_cores.saturating_sub(1)).clamp(4, 8)
            } else {
                (logical_cores / 2).clamp(2, 6)
            };
            let buf = if ram_total_gb >= 16.0 { 256 } else { 128 };
            (threads, buf)
        }
        HardwareTier::Powerful => {
            let threads = if has_ssd {
                logical_cores.clamp(8, 32)
            } else {
                (logical_cores / 2).clamp(4, 8)
            };
            let buf = if ram_total_gb >= 32.0 { 1024 } else { 512 };
            (threads, buf)
        }
    }
}

/// Applies Windows OS process priority (`BELOW_NORMAL_PRIORITY_CLASS` in background mode).
pub fn apply_os_background_priority(background: bool) {
    #[cfg(windows)]
    {
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetPriorityClass(h_process: isize, dw_priority_class: u32) -> i32;
        }
        let class = if background {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        // SAFETY: `GetCurrentProcess()` returns a valid pseudo-handle for the current process.
        unsafe {
            let _ = SetPriorityClass(GetCurrentProcess(), class);
        }
    }
    #[cfg(not(windows))]
    let _ = background;
}

fn spawn_gpu_probe(target: Arc<Mutex<GpuState>>) {
    std::thread::spawn(move || {
        let probed = query_gpu_metrics();
        if let Ok(mut g) = target.lock() {
            if let Some((name, total_gb, used_gb, pct)) = probed {
                g.name = name;
                g.vram_total_gb = total_gb;
                g.vram_used_gb = used_gb;
                g.vram_used_percent = pct;
            }
            g.last_checked = Some(Instant::now());
            g.probing = false;
        }
    });
}

fn query_gpu_metrics() -> Option<(String, f64, f64, f32)> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        // 1. Fast native NVIDIA SMI query (~15 ms, gives live used/total VRAM)
        if let Ok(out) = std::process::Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,memory.total,memory.used",
                "--format=csv,noheader,nounits",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = text.lines().next() {
                let parts: Vec<&str> = line.split(',').map(str::trim).collect();
                if parts.len() >= 3
                    && let (Ok(total_mb), Ok(used_mb)) =
                        (parts[1].parse::<f64>(), parts[2].parse::<f64>())
                {
                    let total_gb = total_mb / 1024.0;
                    let used_gb = used_mb / 1024.0;
                    let pct = if total_mb > 0.0 {
                        ((used_mb / total_mb) * 100.0) as f32
                    } else {
                        0.0
                    };
                    return Some((parts[0].to_owned(), total_gb, used_gb, pct));
                }
            }
        }

        // 2. Fallback via WMI / CIM for AMD / Intel GPUs
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-CimInstance Win32_VideoController | Select-Object -First 1 | ForEach-Object { \"$($_.Name)|$($_.AdapterRAM)\" }",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some((name, ram_str)) = text.trim().split_once('|') {
                let total_bytes = ram_str.trim().parse::<f64>().unwrap_or(0.0);
                let total_gb = total_bytes / (1024.0 * 1024.0 * 1024.0);
                return Some((name.trim().to_owned(), total_gb, 0.0, 0.0));
            }
        }
    }
    None
}

/// Applies disk- and CPU-aware hardware auto-tuning to `AppSettings`.
pub fn apply_hardware_auto_tuning(settings: &mut AppSettings, hw: &HardwareInfo) {
    if !settings.auto_hardware_tuning {
        return;
    }
    settings.thread_count = hw.recommended_threads;
    settings.io_buffer_size_kb = hw.recommended_buffer_kb;
    settings.enable_cache = true;
}

/// Resolves the `StorageKind` and mount point for a given filesystem path.
#[must_use]
pub fn storage_kind_for_path(hw: &HardwareInfo, path: &Path) -> Option<(String, StorageKind)> {
    let norm = path
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_ascii_lowercase();
    hw.disks
        .iter()
        .filter(|d| {
            let m = d
                .mount_point
                .trim_start_matches(r"\\?\")
                .to_ascii_lowercase();
            !m.is_empty() && norm.starts_with(&m)
        })
        .max_by_key(|d| d.mount_point.len())
        .map(|d| (d.mount_point.clone(), d.storage_kind))
}

/// Computes `(threads, buffer_kb)` tailored to the exact storage device (`NVMe` / `SSD` / `HDD` / `USB`).
#[must_use]
pub fn tuning_for_storage(kind: StorageKind, hw: &HardwareInfo) -> (usize, usize) {
    let cores = hw.logical_cores.max(1);
    match kind {
        StorageKind::Nvme => (
            cores.clamp(8, 32),
            if hw.ram_total_gb >= 16.0 { 1024 } else { 512 },
        ),
        StorageKind::SataSsd => (
            (cores.saturating_sub(1)).clamp(4, 12),
            if hw.ram_total_gb >= 16.0 { 512 } else { 256 },
        ),
        // HDD (Winchester) & USB: keep parallel readers low to avoid mechanical head thrashing
        StorageKind::Hdd => (2.min(cores), 256),
        StorageKind::Usb => (2.min(cores), 128),
    }
}

/// Applies per-disk tuning based on the slowest involved disk (`source` or `dest`).
pub fn apply_disk_profile_for_paths(
    settings: &mut AppSettings,
    hw: &HardwareInfo,
    sources: &[PathBuf],
    dest: &Path,
) -> Option<(String, StorageKind, usize, usize)> {
    if !settings.auto_hardware_tuning {
        return None;
    }
    let mut candidates = Vec::new();
    if let Some(src) = sources.first()
        && let Some(hit) = storage_kind_for_path(hw, src)
    {
        candidates.push(hit);
    }
    if !dest.as_os_str().is_empty()
        && let Some(hit) = storage_kind_for_path(hw, dest)
    {
        candidates.push(hit);
    }
    // Choose the bottleneck storage profile (USB < HDD < SSD < NVMe) so we never thrash an HDD
    let (mount, kind) = candidates.into_iter().max_by_key(|(_, k)| match k {
        StorageKind::Usb => 4,
        StorageKind::Hdd => 3,
        StorageKind::SataSsd => 2,
        StorageKind::Nvme => 1,
    })?;
    let (threads, buf_kb) = tuning_for_storage(kind, hw);
    settings.thread_count = threads;
    settings.io_buffer_size_kb = buf_kb;
    Some((mount, kind, threads, buf_kb))
}

fn spawn_disk_bus_probe(target: Arc<Mutex<HashMap<String, StorageKind>>>) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps = "$d=@{}; Get-PhysicalDisk | ForEach-Object { $d[$_.DeviceId] = \"$($_.BusType)|$($_.MediaType)\" }; Get-Partition | Where-Object { $_.DriveLetter } | ForEach-Object { $info=$d[$_.DiskNumber.ToString()]; if ($info) { \"$($_.DriveLetter):|$info\" } }";
        if let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut map = HashMap::new();
            for line in text.lines() {
                let parts: Vec<&str> = line.trim().split('|').collect();
                if parts.len() >= 3 {
                    let drive = parts[0].trim().to_ascii_uppercase();
                    let bus = parts[1].trim().to_ascii_lowercase();
                    let media = parts[2].trim().to_ascii_lowercase();
                    let kind = if bus == "nvme" {
                        StorageKind::Nvme
                    } else if bus == "usb" {
                        StorageKind::Usb
                    } else if media == "ssd" {
                        StorageKind::SataSsd
                    } else {
                        StorageKind::Hdd
                    };
                    map.insert(drive, kind);
                }
            }
            if let Ok(mut guard) = target.lock() {
                *guard = map;
            }
        }
    });
    #[cfg(not(windows))]
    let _ = target;
}

/// Queries `(total_bytes, available_bytes)` for the disk/mount matching `path`.
#[must_use]
pub fn disk_space_info_for(path: &PathHint) -> Option<(u64, u64)> {
    let raw = std::path::Path::new(&path.0);
    let abs = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| raw.to_path_buf(), |cwd| cwd.join(raw))
    };
    let resolved = abs.canonicalize().unwrap_or(abs);
    let norm = resolved
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_ascii_lowercase();

    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| {
            let m = d
                .mount_point()
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_ascii_lowercase();
            !m.is_empty() && norm.starts_with(&m)
        })
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| (d.total_space(), d.available_space()))
}

/// Queries available free space in bytes for the mount matching `path`.
#[must_use]
pub fn available_space_bytes_for(path: &PathHint) -> Option<u64> {
    disk_space_info_for(path).map(|(_, avail)| avail)
}

/// Newtype wrapper avoiding raw string ambiguity for disk space queries.
pub struct PathHint(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_hardware_tiers_correctly() {
        assert_eq!(classify_hardware_tier(2, 4.0, false, 0.0), HardwareTier::Weak);
        assert_eq!(classify_hardware_tier(8, 16.0, true, 4.0), HardwareTier::Standard);
        assert_eq!(classify_hardware_tier(16, 32.0, true, 8.0), HardwareTier::Powerful);
    }

    #[test]
    fn tunes_threads_per_storage_kind() {
        let hw = HardwareInfo {
            logical_cores: 16,
            ram_total_gb: 32.0,
            ..Default::default()
        };
        let (nvme_t, nvme_b) = tuning_for_storage(StorageKind::Nvme, &hw);
        let (ssd_t, ssd_b) = tuning_for_storage(StorageKind::SataSsd, &hw);
        let (hdd_t, hdd_b) = tuning_for_storage(StorageKind::Hdd, &hw);
        assert!(nvme_t >= ssd_t);
        assert!(nvme_b >= ssd_b);
        assert_eq!(hdd_t, 2);
        assert_eq!(hdd_b, 256);
    }
}
