use std::{env, fs};

// Only copy named fields. Raw procfs and uevent records include process and device identifiers.
fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once([':', '='])?;
        (key.trim_end() == name).then(|| value.trim().trim_matches(['"', '\'']))
    })
}

pub(super) fn environment() -> String {
    let os = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_else(|_| "n/a".into());
    let cpu = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let memory = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut report = format!(
        "OS: {}\nKernel: Linux {} {}\nCPU: {}\nAvailable logical CPUs: {}\nRAM: {}\n",
        field(&os, "PRETTY_NAME")
            .or_else(|| field(&os, "NAME"))
            .unwrap_or("n/a"),
        kernel.trim(),
        env::consts::ARCH,
        field(&cpu, "model name")
            .or_else(|| field(&cpu, "Hardware"))
            .unwrap_or("n/a"),
        std::thread::available_parallelism().map_or_else(|_| "n/a".into(), |n| n.to_string()),
        field(&memory, "MemTotal").unwrap_or("n/a"),
    );
    if let Ok(session) = env::var("XDG_SESSION_TYPE")
        && matches!(session.as_str(), "wayland" | "x11" | "tty")
    {
        report.push_str(&format!("XDG session type: {session}\n"));
    }
    if let Ok(version) = fs::read_to_string("/sys/module/nvidia/version") {
        report.push_str(&format!("NVIDIA kernel module: {}\n", version.trim()));
    }
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        let mut cards = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(index) = name
                .strip_prefix("card")
                .and_then(|s| s.parse::<u32>().ok())
            {
                let data =
                    fs::read_to_string(entry.path().join("device/uevent")).unwrap_or_default();
                cards.push(format!(
                    "DRM card{index}: PCI {} driver {}\n",
                    field(&data, "PCI_ID").unwrap_or("n/a"),
                    field(&data, "DRIVER").unwrap_or("n/a"),
                ));
            }
        }
        cards.sort_unstable();
        report.push_str(&cards.concat());
    }
    report
}

pub(super) fn resources() -> String {
    let memory = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    // The final loadavg fields include the most recently allocated PID.
    let load = fs::read_to_string("/proc/loadavg")
        .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|_| "n/a".into());
    let fds = fs::read_dir("/proc/self/fd")
        .map(|entries| entries.count().saturating_sub(1).to_string()) // Exclude the directory itself.
        .unwrap_or_else(|_| "n/a".into());
    format!(
        "Available RAM: {}\nFree swap: {}\nLoad (1/5/15 min): {load}\nProcess RSS: {} (peak {})\nThreads: {}\nOpen file descriptors: {fds}\n",
        field(&memory, "MemAvailable").unwrap_or("n/a"),
        field(&memory, "SwapFree").unwrap_or("n/a"),
        field(&status, "VmRSS").unwrap_or("n/a"),
        field(&status, "VmHWM").unwrap_or("n/a"),
        field(&status, "Threads").unwrap_or("n/a"),
    )
}
