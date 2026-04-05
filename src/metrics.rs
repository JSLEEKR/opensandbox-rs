//! Metrics collection for the sandbox manager.

use crate::sandbox::types::SystemMetrics;

/// Collect current system metrics.
pub fn collect_metrics(sandbox_count: usize) -> SystemMetrics {
    let cpu_count = num_cpus();
    let (mem_total, mem_used) = memory_info();

    SystemMetrics {
        cpu_count,
        cpu_used_pct: cpu_usage_estimate(),
        mem_total_mib: mem_total,
        mem_used_mib: mem_used,
        sandbox_count,
        timestamp: chrono::Utc::now().timestamp_millis(),
    }
}

/// Get the number of logical CPUs.
fn num_cpus() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

/// Estimate CPU usage (simplified — returns 0.0 as we don't have /proc on Windows).
/// A production implementation would sample /proc/stat on Linux or use WMI on Windows.
fn cpu_usage_estimate() -> f64 {
    // Placeholder: real implementation would track CPU time deltas
    0.0
}

/// Get total and used memory in MiB.
fn memory_info() -> (f64, f64) {
    // On Windows, we can't easily read /proc/meminfo.
    // Return placeholder values. A production version would use platform-specific APIs.
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = std::fs::read_to_string("/proc/meminfo") {
            let mut total_kb: u64 = 0;
            let mut available_kb: u64 = 0;

            for line in content.lines() {
                if line.starts_with("MemTotal:") {
                    total_kb = parse_meminfo_value(line);
                } else if line.starts_with("MemAvailable:") {
                    available_kb = parse_meminfo_value(line);
                }
            }

            let total_mib = total_kb as f64 / 1024.0;
            let used_mib = (total_kb - available_kb) as f64 / 1024.0;
            return (total_mib, used_mib);
        }
    }

    // Fallback for non-Linux platforms
    (0.0, 0.0)
}

#[cfg(target_os = "linux")]
fn parse_meminfo_value(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collect_metrics() {
        let metrics = collect_metrics(5);
        assert!(metrics.cpu_count >= 1);
        assert_eq!(metrics.sandbox_count, 5);
        assert!(metrics.timestamp > 0);
    }

    #[test]
    fn test_num_cpus() {
        let cpus = num_cpus();
        assert!(cpus >= 1);
    }

    #[test]
    fn test_memory_info() {
        let (total, used) = memory_info();
        // On non-Linux, these will be 0.0
        assert!(total >= 0.0);
        assert!(used >= 0.0);
    }

    #[test]
    fn test_cpu_usage_estimate() {
        let usage = cpu_usage_estimate();
        assert!(usage >= 0.0);
        assert!(usage <= 100.0);
    }

    #[test]
    fn test_metrics_serialization() {
        let metrics = collect_metrics(3);
        let json = serde_json::to_string(&metrics).unwrap();
        assert!(json.contains("cpu_count"));
        assert!(json.contains("sandbox_count"));

        let parsed: SystemMetrics = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.sandbox_count, 3);
    }

    #[test]
    fn test_metrics_zero_sandboxes() {
        let metrics = collect_metrics(0);
        assert_eq!(metrics.sandbox_count, 0);
    }
}
