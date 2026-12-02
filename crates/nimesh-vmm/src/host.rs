use std::fs;
use std::process::{Command, Stdio};

pub const NEEDED_JAILER: &str = "Phase 10 (jailer)";
pub const NEEDED_INFO: &str = "information only";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Pass,
    Info,
    Warn,
}

impl Level {
    pub fn label(&self) -> &'static str {
        match self {
            Level::Pass => "PASS",
            Level::Info => "INFO",
            Level::Warn => "WARN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub id: &'static str,
    pub title: &'static str,
    pub level: Level,
    pub detail: String,
    pub needed_for: &'static str,
    pub hint: Option<String>,
}

impl Check {
    fn new(id: &'static str, title: &'static str, level: Level, detail: impl Into<String>, needed_for: &'static str) -> Check {
        Check { id, title, level, detail: detail.into(), needed_for, hint: None }
    }

    fn hint(mut self, hint: impl Into<String>) -> Check {
        self.hint = Some(hint.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostReport {
    pub checks: Vec<Check>,
}

impl HostReport {
    pub fn warnings(&self) -> Vec<&Check> {
        self.checks.iter().filter(|c| c.level == Level::Warn).collect()
    }

    pub fn find(&self, id: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ids {
    pub uid: u32,
    pub euid: u32,
}

pub trait HostEnv {
    fn os(&self) -> String;
    fn read(&self, path: &str) -> Option<String>;
    fn passwordless_sudo(&self) -> bool;
    fn cpus(&self) -> usize;
}

pub struct RealHost;

impl HostEnv for RealHost {
    fn os(&self) -> String {
        std::env::consts::OS.to_string()
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(path).ok()
    }

    fn passwordless_sudo(&self) -> bool {
        Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn cpus(&self) -> usize {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    }
}

pub fn cpu_model(cpuinfo: &str) -> Option<String> {
    cpuinfo
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == "model name")
        .map(|(_, v)| v.trim().to_string())
}

pub fn meminfo_kib(meminfo: &str, key: &str) -> Option<u64> {
    meminfo
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == key)
        .and_then(|(_, v)| v.split_whitespace().next()?.parse().ok())
}

pub fn status_field(status: &str, key: &str) -> Option<String> {
    status
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
}

pub fn parse_ids(status: &str) -> Option<Ids> {
    let uids = status_field(status, "Uid")?;
    let mut fields = uids.split_whitespace().map(|v| v.parse::<u32>().ok());
    let uid = fields.next()??;
    let euid = fields.next()??;
    Some(Ids { uid, euid })
}

pub fn probe() -> HostReport {
    probe_with(&RealHost)
}

pub fn probe_with(env: &dyn HostEnv) -> HostReport {
    let os_name = env.os();
    let mut checks = vec![
        Check::new("os", "Operating system", Level::Pass, os_name.clone(), NEEDED_INFO),
        cpu_check(env),
        memory_check(env),
    ];
    if os_name == "linux" {
        let status = env.read("/proc/self/status").unwrap_or_default();
        checks.push(cgroup_check(env));
        checks.push(userns_check(env));
        checks.push(seccomp_check(&status));
        checks.push(privilege_check(env, parse_ids(&status)));
    } else {
        checks.push(
            Check::new("jailer", "Jailer support", Level::Warn, format!("not available on {os_name}"), NEEDED_JAILER)
                .hint("the jailer uses Linux namespaces, cgroups and seccomp"),
        );
    }
    HostReport { checks }
}

fn cpu_check(env: &dyn HostEnv) -> Check {
    let model = env.read("/proc/cpuinfo").and_then(|c| cpu_model(&c));
    let detail = match model {
        Some(m) => format!("{} available ({m})", env.cpus()),
        None => format!("{} available", env.cpus()),
    };
    Check::new("cpus", "Host CPUs", Level::Info, detail, NEEDED_INFO)
}

fn memory_check(env: &dyn HostEnv) -> Check {
    let meminfo = env.read("/proc/meminfo").unwrap_or_default();
    let total = meminfo_kib(&meminfo, "MemTotal").map(|k| k >> 10);
    let avail = meminfo_kib(&meminfo, "MemAvailable").map(|k| k >> 10);
    let detail = match (total, avail) {
        (Some(t), Some(a)) => format!("{t} MiB total, {a} MiB available"),
        (Some(t), None) => format!("{t} MiB total"),
        _ => "unknown".into(),
    };
    Check::new("memory", "Host memory", Level::Info, detail, NEEDED_INFO)
}

fn cgroup_check(env: &dyn HostEnv) -> Check {
    match env.read("/sys/fs/cgroup/cgroup.controllers") {
        Some(controllers) => {
            let list = controllers.split_whitespace().collect::<Vec<_>>().join(" ");
            let has = |c: &str| list.split(' ').any(|x| x == c);
            if has("cpu") && has("memory") && has("pids") {
                Check::new("cgroup-v2", "cgroup v2", Level::Pass, list, NEEDED_JAILER)
            } else {
                Check::new("cgroup-v2", "cgroup v2", Level::Warn, format!("controllers: {list}"), NEEDED_JAILER)
                    .hint("the jailer needs the cpu, memory and pids controllers")
            }
        }
        None => Check::new("cgroup-v2", "cgroup v2", Level::Warn, "not mounted at /sys/fs/cgroup", NEEDED_JAILER)
            .hint("resource limits in the jailer need a unified cgroup v2 hierarchy"),
    }
}

fn userns_check(env: &dyn HostEnv) -> Check {
    if env.read("/proc/sys/kernel/unprivileged_userns_clone").map(|v| v.trim() == "0").unwrap_or(false) {
        return Check::new("userns", "User namespaces", Level::Warn, "unprivileged user namespaces disabled", NEEDED_JAILER);
    }
    match env.read("/proc/sys/user/max_user_namespaces").and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => Check::new("userns", "User namespaces", Level::Warn, "max_user_namespaces is 0", NEEDED_JAILER),
        Some(n) => Check::new("userns", "User namespaces", Level::Pass, format!("up to {n}"), NEEDED_JAILER),
        None => Check::new("userns", "User namespaces", Level::Warn, "unknown", NEEDED_JAILER),
    }
}

fn seccomp_check(status: &str) -> Check {
    match status_field(status, "Seccomp") {
        Some(mode) => Check::new("seccomp", "seccomp filters", Level::Pass, format!("supported (current mode {mode})"), NEEDED_JAILER),
        None => Check::new("seccomp", "seccomp filters", Level::Warn, "not reported by the kernel", NEEDED_JAILER),
    }
}

fn privilege_check(env: &dyn HostEnv, ids: Option<Ids>) -> Check {
    match ids {
        Some(ids) if ids.euid == 0 => Check::new("privileges", "Root privileges", Level::Pass, "running as root", NEEDED_JAILER),
        Some(ids) => {
            if env.passwordless_sudo() {
                Check::new("privileges", "Root privileges", Level::Pass, format!("uid {} with passwordless sudo", ids.uid), NEEDED_JAILER)
            } else {
                Check::new("privileges", "Root privileges", Level::Warn, format!("uid {} without passwordless sudo", ids.uid), NEEDED_JAILER)
                    .hint("jailer tests that need root will be skipped")
            }
        }
        None => Check::new("privileges", "Root privileges", Level::Warn, "unknown", NEEDED_JAILER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeHost {
        os: &'static str,
        files: HashMap<&'static str, String>,
        sudo: bool,
    }

    impl FakeHost {
        fn healthy() -> FakeHost {
            let mut files = HashMap::new();
            files.insert("/proc/cpuinfo", "model name\t: Test CPU\nflags\t\t: fpu lm\n".to_string());
            files.insert("/sys/fs/cgroup/cgroup.controllers", "cpuset cpu io memory pids\n".to_string());
            files.insert("/proc/sys/user/max_user_namespaces", "63000\n".to_string());
            files.insert("/proc/self/status", "Name:\tnimesh\nUid:\t1000\t1000\t1000\t1000\nSeccomp:\t0\n".to_string());
            files.insert("/proc/meminfo", "MemTotal:       16384000 kB\nMemAvailable:   12000000 kB\n".to_string());
            FakeHost { os: "linux", files, sudo: false }
        }
    }

    impl HostEnv for FakeHost {
        fn os(&self) -> String {
            self.os.to_string()
        }
        fn read(&self, path: &str) -> Option<String> {
            self.files.get(path).cloned()
        }
        fn passwordless_sudo(&self) -> bool {
            self.sudo
        }
        fn cpus(&self) -> usize {
            4
        }
    }

    #[test]
    fn parses_proc_files() {
        assert_eq!(cpu_model("model name\t: AMD Ryzen 5\n").as_deref(), Some("AMD Ryzen 5"));
        assert_eq!(meminfo_kib("MemTotal:  2048 kB\n", "MemTotal"), Some(2048));
        assert_eq!(meminfo_kib("MemTotal:  2048 kB\n", "MemFree"), None);
        assert_eq!(status_field("Seccomp:\t2\n", "Seccomp").as_deref(), Some("2"));
        assert_eq!(parse_ids("Uid:\t1000\t0\t0\t0\n"), Some(Ids { uid: 1000, euid: 0 }));
        assert_eq!(parse_ids("Uid:\tx\n"), None);
        assert_eq!(parse_ids("Name:\tnimesh\n"), None);
    }

    #[test]
    fn healthy_linux_host_reports_everything() {
        let r = probe_with(&FakeHost::healthy());
        assert_eq!(r.find("cpus").unwrap().detail, "4 available (Test CPU)");
        assert_eq!(r.find("memory").unwrap().detail, "16000 MiB total, 11718 MiB available");
        assert_eq!(r.find("cgroup-v2").unwrap().level, Level::Pass);
        assert_eq!(r.find("seccomp").unwrap().level, Level::Pass);
        assert_eq!(r.find("privileges").unwrap().level, Level::Warn);
        assert!(r.find("kvm-device").is_none());
        assert_eq!(r.warnings().len(), 1);
    }

    #[test]
    fn other_systems_only_lose_the_jailer() {
        let host = FakeHost { os: "windows", files: HashMap::new(), sudo: false };
        let r = probe_with(&host);
        assert_eq!(r.find("os").unwrap().level, Level::Pass);
        assert_eq!(r.find("jailer").unwrap().level, Level::Warn);
        assert_eq!(r.find("memory").unwrap().detail, "unknown");
        assert!(r.find("cgroup-v2").is_none());
    }

    #[test]
    fn root_or_sudo_passes_privilege_check() {
        let mut host = FakeHost::healthy();
        host.sudo = true;
        assert_eq!(probe_with(&host).find("privileges").unwrap().level, Level::Pass);
        host.sudo = false;
        host.files.insert("/proc/self/status", "Uid:\t0\t0\t0\t0\nSeccomp:\t0\n".into());
        assert_eq!(probe_with(&host).find("privileges").unwrap().detail, "running as root");
    }

    #[test]
    fn jailer_problems_are_warnings() {
        let mut host = FakeHost::healthy();
        host.files.remove("/sys/fs/cgroup/cgroup.controllers");
        host.files.insert("/proc/sys/kernel/unprivileged_userns_clone", "0\n".into());
        let r = probe_with(&host);
        assert_eq!(r.find("cgroup-v2").unwrap().level, Level::Warn);
        assert_eq!(r.find("userns").unwrap().level, Level::Warn);
        assert_eq!(r.warnings().len(), 3);
    }
}
