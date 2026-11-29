//! This computer's load as `chatOrchestration.capabilities` tells agents
//! (`machine`), ported from T3 Code's host pressure: memory, CPU, IO and disk
//! pressure graded `none`, `elevated` or `severe`, plus free memory and disk,
//! so an agent can pick a less loaded machine or wait.
//!
//! Pressure comes from Linux PSI (`/proc/pressure/*`). Without PSI, CPU falls
//! back to the one-minute load average per CPU (not on Windows, which has
//! none) and memory to the share of memory still available. Disk is the free
//! space on the volume that holds the home directory.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use sysinfo::{Disks, System};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const GB: f64 = 1e9;
/// Long enough for `sysinfo` to measure CPU use between two refreshes.
const CPU_SAMPLE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    None,
    Elevated,
    Severe,
}

impl Level {
    fn wire(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Elevated => "elevated",
            Self::Severe => "severe",
        }
    }
}

/// What one reading saw; `None` where nothing could be read.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LoadSample {
    pub memory_some: Option<f64>,
    pub memory_full: Option<f64>,
    pub cpu_some: Option<f64>,
    pub io_full: Option<f64>,
    pub load_per_cpu: Option<f64>,
    pub memory_available: u64,
    pub memory_total: u64,
    pub disk_free: Option<u64>,
    pub disk_total: Option<u64>,
}

/// A PSI file's `some` or `full` average (`avg10`, `avg60`), in percent.
pub(crate) fn psi_average(text: &str, kind: &str, window: &str) -> Option<f64> {
    let line = text
        .lines()
        .find(|line| line.split_whitespace().next() == Some(kind))?;
    line.split_whitespace()
        .find_map(|field| field.strip_prefix(window)?.strip_prefix('='))
        .and_then(|value| value.parse().ok())
}

fn grade(value: Option<f64>, elevated: f64, severe: f64) -> Level {
    match value {
        Some(value) if value >= severe => Level::Severe,
        Some(value) if value >= elevated => Level::Elevated,
        _ => Level::None,
    }
}

/// The levels T3 Code uses: `full` means every task waited, `some` that some
/// did; CPU and IO over a minute, so a build's burst is not an overload.
pub(crate) fn levels(sample: &LoadSample) -> [(&'static str, Level); 4] {
    let memory = if sample.memory_some.is_some() || sample.memory_full.is_some() {
        grade(sample.memory_some, 10.0, f64::INFINITY).max(grade(sample.memory_full, 2.0, 10.0))
    } else if sample.memory_total > 0 {
        let available = sample.memory_available as f64 / sample.memory_total as f64 * 100.0;
        grade(Some(100.0 - available), 90.0, 95.0)
    } else {
        Level::None
    };
    let cpu = match (sample.cpu_some, sample.load_per_cpu) {
        (Some(some), _) => grade(Some(some), 25.0, 60.0),
        (None, load) => grade(load, 1.5, 3.0),
    };
    let io = grade(sample.io_full, 10.0, 30.0);
    let disk = match (sample.disk_free, sample.disk_total) {
        (Some(free), Some(total)) => {
            let (free, total) = (free as f64, total as f64);
            if free < (5.0 * GIB).min(total * 0.05) {
                Level::Severe
            } else if free < (20.0 * GIB).min(total * 0.15) {
                Level::Elevated
            } else {
                Level::None
            }
        }
        _ => Level::None,
    };
    [("memory", memory), ("cpu", cpu), ("io", io), ("disk", disk)]
}

fn gigabytes(bytes: u64) -> f64 {
    (bytes as f64 / GB * 10.0).round() / 10.0
}

/// The `machine` block for one sample and the CPU use measured with it.
pub(crate) fn machine_json(sample: &LoadSample, cpu_count: usize, cpu_used: Option<f32>) -> Value {
    let pressure: serde_json::Map<String, Value> = levels(sample)
        .into_iter()
        .map(|(kind, level)| (kind.to_owned(), json!(level.wire())))
        .collect();
    json!({
        "pressure": pressure,
        "cpuCount": cpu_count,
        "cpuUsedPercent": cpu_used.map(|used| used.round() as i64),
        "memoryAvailableGb": gigabytes(sample.memory_available),
        "memoryTotalGb": gigabytes(sample.memory_total),
        "diskFreeGb": sample.disk_free.map(gigabytes),
    })
}

fn read_psi(kind: &str) -> String {
    std::fs::read_to_string(format!("/proc/pressure/{kind}")).unwrap_or_default()
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Free and total bytes of the disk whose mount point holds `path`.
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| (disk.available_space(), disk.total_space()))
}

/// Reads this computer's load now. Blocks for a quarter second to measure CPU
/// use, so call it off the async runtime.
pub(crate) fn machine_load() -> Value {
    let mut system = System::new();
    system.refresh_cpu_usage();
    std::thread::sleep(CPU_SAMPLE.max(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL));
    system.refresh_cpu_usage();
    system.refresh_memory();
    let cpu_count = system.cpus().len().max(1);
    let memory_psi = read_psi("memory");
    let cpu_some = psi_average(&read_psi("cpu"), "some", "avg60");
    let load_per_cpu = (cpu_some.is_none() && !cfg!(windows))
        .then(|| System::load_average().one / cpu_count as f64);
    let disk = home().as_deref().and_then(disk_space);
    let sample = LoadSample {
        memory_some: psi_average(&memory_psi, "some", "avg10"),
        memory_full: psi_average(&memory_psi, "full", "avg10"),
        cpu_some,
        io_full: psi_average(&read_psi("io"), "full", "avg60"),
        load_per_cpu,
        memory_available: system.available_memory(),
        memory_total: system.total_memory(),
        disk_free: disk.map(|(free, _)| free),
        disk_total: disk.map(|(_, total)| total),
    };
    machine_json(&sample, cpu_count, Some(system.global_cpu_usage()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PSI: &str = "some avg10=12.50 avg60=30.00 avg300=1.00 total=1\nfull avg10=3.00 avg60=11.00 avg300=0.00 total=1\n";

    #[test]
    fn psi_lines_read_by_kind_and_window() {
        assert_eq!(psi_average(PSI, "some", "avg10"), Some(12.5));
        assert_eq!(psi_average(PSI, "full", "avg60"), Some(11.0));
        assert_eq!(psi_average("", "some", "avg10"), None);
        assert_eq!(psi_average("some avg10=x", "some", "avg10"), None);
    }

    #[test]
    fn pressure_grades_like_t3_code() {
        let calm = LoadSample {
            memory_available: 8 << 30,
            memory_total: 16 << 30,
            disk_free: Some(200 << 30),
            disk_total: Some(500 << 30),
            ..LoadSample::default()
        };
        assert!(levels(&calm).iter().all(|(_, level)| *level == Level::None));
        let loaded = LoadSample {
            memory_some: Some(12.5),
            memory_full: Some(11.0),
            cpu_some: Some(30.0),
            io_full: Some(31.0),
            disk_free: Some(3 << 30),
            disk_total: Some(500 << 30),
            ..calm.clone()
        };
        assert_eq!(
            levels(&loaded).map(|(_, level)| level),
            [Level::Severe, Level::Elevated, Level::Severe, Level::Severe]
        );
        // Without PSI: the load average per CPU and the memory still available.
        let fallback = LoadSample {
            load_per_cpu: Some(2.0),
            memory_available: 1 << 29,
            memory_total: 16 << 30,
            ..LoadSample::default()
        };
        assert_eq!(
            levels(&fallback).map(|(_, level)| level),
            [Level::Severe, Level::Elevated, Level::None, Level::None]
        );
    }

    #[test]
    fn the_block_reports_gigabytes_and_levels() {
        let sample = LoadSample {
            memory_available: 4_000_000_000,
            memory_total: 16_000_000_000,
            disk_free: Some(123_456_789_000),
            disk_total: Some(500_000_000_000),
            ..LoadSample::default()
        };
        let block = machine_json(&sample, 8, Some(42.4));
        assert_eq!(block["memoryAvailableGb"], 4.0);
        assert_eq!(block["diskFreeGb"], 123.5);
        assert_eq!(block["cpuUsedPercent"], 42);
        assert_eq!(block["pressure"]["disk"], "none");
        let live = machine_load();
        assert!(live["cpuCount"].as_u64().unwrap() >= 1);
        assert!(live["pressure"]["memory"].is_string());
    }
}
