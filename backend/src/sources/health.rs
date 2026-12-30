//! A server's health: one fixed, read-only script runs there, and this file turns what it prints into numbers.
//! What counts as a problem is decided by the rules here, never by a model.
use anyhow::ensure;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The same for every server, with nothing from a user in it. Reads the counters twice, a second apart, because CPU use
/// is the difference between them. Process names only: command lines can have passwords in them.
pub const SCRIPT: &str = r#"export LC_ALL=C
[ -r /proc/stat ] || { echo @@unsupported; exit 0; }
echo @@os; cat /etc/os-release 2>/dev/null
echo @@page; getconf PAGESIZE 2>/dev/null
echo @@uptime; cat /proc/uptime
echo @@load; cat /proc/loadavg
echo @@memory; cat /proc/meminfo
echo @@cpu1; grep ^cpu /proc/stat
echo @@processes1; cat /proc/[0-9]*/stat 2>/dev/null
sleep 1
echo @@cpu2; grep ^cpu /proc/stat
echo @@processes2; cat /proc/[0-9]*/stat 2>/dev/null
if command -v systemctl >/dev/null 2>&1; then
failed=$(systemctl list-units --failed --no-legend --plain --no-pager 2>/dev/null) && { echo @@failed; echo "$failed"; }
fi
echo @@disks; df -Pkl 2>/dev/null || df -Pk 2>/dev/null
exit 0"#;

const TOP: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warning,
    Critical,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Memory {
    pub total_kb: u64,
    /// Without the file cache, which Linux gives back when a program needs it.
    pub used_kb: u64,
    pub percent: f64,
    pub swap_total_kb: u64,
    pub swap_used_kb: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Disk {
    pub mount: String,
    pub total_kb: u64,
    pub used_kb: u64,
    pub percent: f64,
    pub level: Level,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    /// Of the whole server, like the CPU number above it.
    pub cpu_percent: f64,
    pub memory_kb: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Problem {
    pub level: Level,
    /// "cpu", "memory", "load", "service" or "disk"
    pub about: String,
    pub text: String,
}

/// None and empty mean "could not be read", so the screen never shows a made-up 0.
#[derive(Debug, Serialize, Deserialize)]
pub struct Health {
    pub checked_at: DateTime<Utc>,
    pub os: Option<String>,
    pub uptime_seconds: Option<u64>,
    pub cores: Option<usize>,
    pub cpu_percent: Option<f64>,
    pub memory: Option<Memory>,
    /// Over 1, 5 and 15 minutes.
    pub load: Option<[f64; 3]>,
    /// The fullest first.
    pub disks: Vec<Disk>,
    /// The top ones by CPU and the top ones by memory.
    pub processes: Vec<Process>,
    /// False when the server shows this user only its own processes.
    pub all_processes: bool,
    /// None without systemd.
    pub failed_services: Option<Vec<String>>,
    pub level: Level,
    pub problems: Vec<Problem>,
}

pub fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    (part as f64 / whole as f64 * 1000.0).round().min(1000.0) / 10.0
}

/// The part of the script's output after `@@name`.
fn sections(out: &str) -> HashMap<&str, Vec<&str>> {
    let mut all: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut now = "";
    for line in out.lines() {
        match line.strip_prefix("@@") {
            Some(name) => {
                now = name;
                all.entry(name).or_default();
            }
            None => all.entry(now).or_default().push(line),
        }
    }
    all
}

/// (busy, total) from the "cpu" line. Waiting for a disk counts as idle.
fn cpu_ticks(lines: &[&str]) -> Option<(u64, u64)> {
    let line = lines.iter().find_map(|l| l.strip_prefix("cpu "))?;
    // The later columns (guest time) are already part of the first ones.
    let ticks: Vec<u64> = line.split_whitespace().take(8).filter_map(|n| n.parse().ok()).collect();
    let total: u64 = ticks.iter().sum();
    Some((total.checked_sub(ticks.get(3)? + ticks.get(4).unwrap_or(&0))?, total))
}

struct Counters {
    name: String,
    ticks: u64,
    /// Tells a process from a later one with the same number.
    started: u64,
    pages: u64,
}

fn processes(lines: &[&str]) -> HashMap<u32, Counters> {
    let read = |line: &&str| {
        // The name is in brackets and may itself have spaces and brackets.
        let (start, rest) = line.rsplit_once(')')?;
        let (pid, name) = start.split_once('(')?;
        let f: Vec<&str> = rest.split_whitespace().collect();
        let number = |i: usize| f.get(i)?.parse::<u64>().ok();
        let counters = Counters {
            name: name.chars().filter(|c| !c.is_control()).collect(),
            ticks: number(11)? + number(12)?,
            started: number(19)?,
            pages: number(21)?,
        };
        Some((pid.trim().parse().ok()?, counters))
    };
    lines.iter().filter_map(read).collect()
}

fn memory(lines: &[&str]) -> Option<Memory> {
    let value = |name: &str| -> Option<u64> {
        let line = lines.iter().find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
        line.split_whitespace().next()?.parse().ok()
    };
    let total = value("MemTotal").filter(|t| *t > 0)?;
    // Kernels before 3.14 have no MemAvailable.
    let available = value("MemAvailable").or_else(|| Some(value("MemFree")? + value("Buffers")? + value("Cached")?))?;
    let used = total.saturating_sub(available);
    let swap = value("SwapTotal").unwrap_or(0);
    Some(Memory {
        total_kb: total,
        used_kb: used,
        percent: percent(used, total),
        swap_total_kb: swap,
        swap_used_kb: swap.saturating_sub(value("SwapFree").unwrap_or(0)),
    })
}

fn disks(lines: &[&str]) -> Vec<Disk> {
    let mut found: Vec<(&str, Disk)> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(device), Some(Ok(total)), Some(Ok(used)), Some(Ok(free))) = (
            f.first(),
            f.get(1).map(|n| n.parse::<u64>()),
            f.get(2).map(|n| n.parse::<u64>()),
            f.get(3).map(|n| n.parse::<u64>()),
        ) else {
            continue;
        };
        let mount = f[4..].iter().skip(1).copied().collect::<Vec<_>>().join(" ");
        let memory_only = ["tmpfs", "devtmpfs", "udev", "shm", "none", "efivarfs", "overlay"].contains(device);
        // Snap images are always full, and containers mount single files over /etc.
        if (memory_only && mount != "/") || total == 0 || device.starts_with("/dev/loop") || mount.starts_with("/etc/") || !mount.starts_with('/') {
            continue;
        }
        let disk = Disk {
            mount,
            total_kb: total,
            used_kb: used,
            // Like df: space kept for root is not free to anyone else.
            percent: percent(used, used + free),
            level: over(percent(used, used + free), 85.0, 95.0),
        };
        // One disk mounted in several places is one disk.
        match found.iter_mut().find(|(d, _)| d == device) {
            Some((_, known)) if known.mount.len() > disk.mount.len() => *known = disk,
            Some(_) => {}
            None => found.push((device, disk)),
        }
    }
    let mut disks: Vec<Disk> = found.into_iter().map(|(_, d)| d).collect();
    disks.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    disks
}

pub fn over(value: f64, warning: f64, critical: f64) -> Level {
    match value {
        v if v >= critical => Level::Critical,
        v if v >= warning => Level::Warning,
        _ => Level::Ok,
    }
}

fn problems(h: &Health) -> Vec<Problem> {
    let mut found = Vec::new();
    let mut add = |level: Level, about: &str, text: String| {
        if level > Level::Ok {
            found.push(Problem {
                level,
                about: about.into(),
                text,
            });
        }
    };
    for d in &h.disks {
        add(d.level, "disk", format!("Disk {} is {:.0}% full", d.mount, d.percent));
    }
    if let Some(m) = &h.memory {
        add(over(m.percent, 85.0, 95.0), "memory", format!("Memory is {:.0}% used", m.percent));
    }
    if let Some(c) = h.cpu_percent {
        add(over(c, 85.0, 95.0), "cpu", format!("CPU is {c:.0}% busy"));
    }
    if let (Some(load), Some(cores)) = (h.load, h.cores) {
        add(
            over(load[1] / cores as f64, 1.0, 2.0),
            "load",
            format!(
                "Load was {:.1} over 5 minutes, for {cores} CPU core{}",
                load[1],
                if cores == 1 { "" } else { "s" }
            ),
        );
    }
    for s in h.failed_services.iter().flatten() {
        add(Level::Warning, "service", format!("Service {s} failed"));
    }
    found.sort_by_key(|p| std::cmp::Reverse(p.level));
    found
}

pub fn parse(out: &str) -> anyhow::Result<Health> {
    let all = sections(out);
    ensure!(!all.contains_key("unsupported"), "Health works on Linux servers only.");
    let part = |name: &str| all.get(name).map(Vec::as_slice).unwrap_or_default();
    let first = |name: &str| part(name).first().copied().unwrap_or_default();

    let (before, after) = (cpu_ticks(part("cpu1")), cpu_ticks(part("cpu2")));
    let passed = before
        .zip(after)
        .map(|(a, b)| (b.0.saturating_sub(a.0), b.1.saturating_sub(a.1)))
        .filter(|(_, t)| *t > 0);
    let cores = part("cpu2").iter().filter(|l| l.starts_with("cpu") && !l.starts_with("cpu ")).count();

    let page_kb = first("page").trim().parse::<u64>().unwrap_or(4096) / 1024;
    let (old, new) = (processes(part("processes1")), processes(part("processes2")));
    let all_processes = new.contains_key(&1);
    let mut running: Vec<Process> = new
        .into_iter()
        .map(|(pid, p)| {
            let used = old.get(&pid).filter(|o| o.started == p.started).map_or(0, |o| p.ticks.saturating_sub(o.ticks));
            Process {
                pid,
                name: p.name,
                cpu_percent: passed.map_or(0.0, |(_, total)| percent(used, total)),
                memory_kb: p.pages.saturating_mul(page_kb),
            }
        })
        .collect();
    running.sort_by(|a, b| b.memory_kb.cmp(&a.memory_kb).then(a.pid.cmp(&b.pid)));
    let mut top: Vec<Process> = running.iter().take(TOP).cloned().collect();
    running.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent).then(b.memory_kb.cmp(&a.memory_kb)));
    for p in running.into_iter().take(TOP) {
        if !top.iter().any(|t| t.pid == p.pid) {
            top.push(p);
        }
    }

    let os = part("os").iter().find_map(|l| l.strip_prefix("PRETTY_NAME="));
    let load: Vec<f64> = first("load").split_whitespace().take(3).filter_map(|n| n.parse().ok()).collect();
    let mut health = Health {
        checked_at: Utc::now(),
        os: os.map(|o| o.trim_matches(['"', '\'']).to_string()).filter(|o| !o.is_empty()),
        uptime_seconds: first("uptime").split_whitespace().next().and_then(|n| n.parse::<f64>().ok()).map(|n| n as u64),
        cores: (cores > 0).then_some(cores),
        cpu_percent: passed.map(|(busy, total)| percent(busy, total)),
        memory: memory(part("memory")),
        load: load.try_into().ok(),
        disks: disks(part("disks")),
        processes: top,
        all_processes,
        failed_services: all
            .get("failed")
            .map(|lines| lines.iter().filter_map(|l| l.split_whitespace().next()).map(String::from).collect()),
        level: Level::Ok,
        problems: Vec::new(),
    };
    ensure!(
        health.cpu_percent.is_some() || health.memory.is_some(),
        "The server answered, but its CPU and memory could not be read."
    );
    health.problems = problems(&health);
    health.level = health.problems.first().map_or(Level::Ok, |p| p.level);
    Ok(health)
}

/// The reading in words, for a model.
pub fn describe(h: &Health) -> String {
    let gb = |kb: u64| format!("{:.1} GB", kb as f64 / 1_048_576.0);
    let unknown = || "could not be read".to_string();
    let mut out = vec![
        format!("Read at: {} UTC", h.checked_at.format("%Y-%m-%d %H:%M:%S")),
        format!("System: {}", h.os.clone().unwrap_or_else(unknown)),
        format!(
            "Up for: {}",
            h.uptime_seconds
                .map_or_else(unknown, |s| format!("{} days {} hours", s / 86_400, s % 86_400 / 3600))
        ),
        format!("CPU cores: {}", h.cores.map_or_else(unknown, |c| c.to_string())),
        format!("CPU busy, over one second: {}", h.cpu_percent.map_or_else(unknown, |c| format!("{c}%"))),
        format!(
            "Load over 1, 5 and 15 minutes: {}",
            h.load.map_or_else(unknown, |l| format!("{}, {}, {}", l[0], l[1], l[2]))
        ),
    ];
    out.push(h.memory.as_ref().map_or_else(
        || format!("Memory: {}", unknown()),
        |m| {
            let swap = format!("swap: {} of {}", gb(m.swap_used_kb), gb(m.swap_total_kb));
            format!(
                "Memory used, without file cache: {} of {} ({}%); {swap}",
                gb(m.used_kb),
                gb(m.total_kb),
                m.percent
            )
        },
    ));
    out.push(format!("Disks:{}", if h.disks.is_empty() { " could not be read" } else { "" }));
    out.extend(
        h.disks
            .iter()
            .map(|d| format!("- {}: {} of {} ({}% full)", d.mount, gb(d.used_kb), gb(d.total_kb), d.percent)),
    );
    out.push(match &h.failed_services {
        None => "Failed services: unknown, systemd was not readable".into(),
        Some(s) if s.is_empty() => "Failed services: none".into(),
        Some(s) => format!("Failed services: {}", s.join(", ")),
    });
    let only = if h.all_processes { "" } else { " (this user sees only its own processes)" };
    out.push(format!("Top processes by CPU and by memory{only}, CPU as a share of the whole server:"));
    out.extend(
        h.processes
            .iter()
            .map(|p| format!("- {} (pid {}): {}% CPU, {:.0} MB", p.name, p.pid, p.cpu_percent, p.memory_kb as f64 / 1024.0)),
    );
    out.push(format!(
        "Problems found by logtrail's fixed limits:{}",
        if h.problems.is_empty() { " none" } else { "" }
    ));
    out.extend(h.problems.iter().map(|p| format!("- {:?}: {}", p.level, p.text)));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 ticks pass on 2 cores: 50 busy, of which 40 are java's.
    const NORMAL: &str = "@@os
NAME=\"Ubuntu\"
PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"
@@page
4096
@@uptime
3628800.50 100.0
@@load
0.50 1.00 0.80 1/200 999
@@memory
MemTotal:       16000000 kB
MemFree:          500000 kB
MemAvailable:    8000000 kB
SwapTotal:       2000000 kB
SwapFree:        1500000 kB
@@cpu1
cpu  100 0 100 800 0 0 0 0 0 0
cpu0 50 0 50 400 0 0 0 0 0 0
cpu1 50 0 50 400 0 0 0 0 0 0
@@processes1
1 (systemd) S 0 1 1 0 -1 0 0 0 0 0 10 10 0 0 20 0 1 0 5 1000 256 0
42 (java) S 1 1 1 0 -1 0 0 0 0 0 100 100 0 0 20 0 1 0 900 1000 262144 0
77 (a) b (c) S 1 1 1 0 -1 0 0 0 0 0 7 7 0 0 20 0 1 0 950 1000 512 0
@@cpu2
cpu  130 0 120 940 10 0 0 0 0 0
cpu0 65 0 60 470 5 0 0 0 0 0
cpu1 65 0 60 470 5 0 0 0 0 0
@@processes2
1 (systemd) S 0 1 1 0 -1 0 0 0 0 0 10 10 0 0 20 0 1 0 5 1000 256 0
42 (java) S 1 1 1 0 -1 0 0 0 0 0 120 120 0 0 20 0 1 0 900 1000 262144 0
77 (a) b (c) S 1 1 1 0 -1 0 0 0 0 0 90 90 0 0 20 0 1 0 999 1000 512 0
@@failed
nginx.service loaded failed failed A web server
@@disks
Filesystem     1024-blocks     Used Available Capacity Mounted on
tmpfs              1000000        0   1000000       0% /run
/dev/loop3           64000    64000         0     100% /snap/core/1
/dev/sda1         50000000 10000000  40000000      20% /
/dev/sda1         50000000 10000000  40000000      20% /var/lib/docker/x
/dev/sdb1         50000000 47000000   3000000      94% /var/my data
";

    #[test]
    fn reads_a_normal_server() {
        let h = parse(NORMAL).unwrap();
        assert_eq!(h.os.as_deref(), Some("Ubuntu 24.04.1 LTS"));
        assert_eq!((h.uptime_seconds, h.cores, h.cpu_percent), (Some(3_628_800), Some(2), Some(25.0)));
        let m = h.memory.as_ref().unwrap();
        assert_eq!((m.used_kb, m.percent, m.swap_used_kb), (8_000_000, 50.0, 500_000));
        let mounts: Vec<(&str, f64)> = h.disks.iter().map(|d| (d.mount.as_str(), d.percent)).collect();
        assert_eq!(mounts, [("/var/my data", 94.0), ("/", 20.0)]);
        let java = h.processes.iter().find(|p| p.name == "java").unwrap();
        assert_eq!((java.cpu_percent, java.memory_kb), (20.0, 1_048_576));
        // A new process that got an old one's number has no CPU use to compare yet.
        let odd = h.processes.iter().find(|p| p.pid == 77).unwrap();
        assert_eq!((odd.name.as_str(), odd.cpu_percent), ("a) b (c", 0.0));
        assert!(h.all_processes);
        assert_eq!(h.failed_services.as_deref(), Some(&["nginx.service".to_string()][..]));
        assert_eq!(h.level, Level::Warning);
        assert_eq!(h.problems.len(), 2, "{:?}", h.problems);
        let text = describe(&h);
        assert!(text.contains("94% full") && text.contains("nginx.service"), "{text}");
    }

    #[test]
    fn missing_parts_are_unknown_not_zero() {
        let h = parse("@@memory\nMemTotal: 1000 kB\nMemAvailable: 30 kB\n@@processes2\n@@disks\noverlay 100 50 50 50% /\n").unwrap();
        assert!(h.cpu_percent.is_none() && h.cores.is_none() && h.load.is_none() && h.failed_services.is_none() && !h.all_processes);
        assert_eq!(h.disks[0].mount, "/");
        assert_eq!(h.level, Level::Critical);
        assert!(parse("").is_err());
        assert!(parse("@@unsupported\n").unwrap_err().to_string().contains("Linux"));
    }

    #[test]
    fn limits() {
        assert_eq!(
            [84.9, 85.0, 94.9, 95.0].map(|v| over(v, 85.0, 95.0)),
            [Level::Ok, Level::Warning, Level::Warning, Level::Critical]
        );
        let load = |l: &str| {
            parse(&NORMAL.replace("0.50 1.00 0.80", l))
                .unwrap()
                .problems
                .iter()
                .find(|p| p.about == "load")
                .map(|p| p.level)
        };
        assert_eq!(
            [load("9 1.9 9"), load("0 2.0 0"), load("0 4.0 0")],
            [None, Some(Level::Warning), Some(Level::Critical)]
        );
    }
}
