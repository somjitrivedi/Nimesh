use crate::error::Error;
use crate::kvm::{Kvm, DEFAULT_KVM_DEVICE, LATER_PHASE_CAPS, REQUIRED_CAPS};
use nimesh_sys::kvm::{cap, KVM_API_VERSION};
use nimesh_sys::os::{self, Ids};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

pub const NEEDED_CORE: &str = "every microVM";
pub const NEEDED_LINUX_BOOT: &str = "Phase 2+ (Linux guests, devices, snapshots)";
pub const NEEDED_JAILER: &str = "Phase 6 (jailer)";
pub const NEEDED_INFO: &str = "information only";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Pass,
    Info,
    Warn,
    Fail,
}

impl Level {
    pub fn label(&self) -> &'static str {
        match self {
            Level::Pass => "PASS",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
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
    pub fn blocking(&self) -> Vec<&Check> {
        self.checks
            .iter()
            .filter(|c| c.level == Level::Fail && c.needed_for == NEEDED_CORE)
            .collect()
    }

    pub fn ready_for_vms(&self) -> bool {
        self.blocking().is_empty()
    }

    pub fn warnings(&self) -> Vec<&Check> {
        self.checks
            .iter()
            .filter(|c| c.level == Level::Warn || (c.level == Level::Fail && c.needed_for != NEEDED_CORE))
            .collect()
    }

    pub fn find(&self, id: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KvmProbe {
    Missing,
    Denied(String),
    Error(String),
    Ready { api_version: i32, vcpu_mmap_size: usize, caps: Vec<(u32, i32)> },
}

pub trait HostEnv {
    fn os(&self) -> String;
    fn read(&self, path: &str) -> Option<String>;
    fn exists(&self, path: &str) -> bool;
    fn owner_gid(&self, path: &str) -> Option<u32>;
    fn ids(&self) -> Option<Ids>;
    fn probe_kvm(&self, path: &str) -> KvmProbe;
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

    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn owner_gid(&self, path: &str) -> Option<u32> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(path).ok().map(|m| m.gid())
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            None
        }
    }

    fn ids(&self) -> Option<Ids> {
        os::ids()
    }

    fn probe_kvm(&self, path: &str) -> KvmProbe {
        match Kvm::open_path(path) {
            Ok(kvm) => KvmProbe::Ready {
                api_version: kvm.api_version().unwrap_or(-1),
                vcpu_mmap_size: kvm.vcpu_mmap_size().unwrap_or(0),
                caps: cap::ALL
                    .iter()
                    .map(|&(c, _)| (c, kvm.check_extension(c).unwrap_or(0)))
                    .collect(),
            },
            Err(Error::Kvm { source, .. }) if source.kind() == ErrorKind::PermissionDenied => {
                KvmProbe::Denied(source.to_string())
            }
            Err(Error::Kvm { source, .. }) if source.kind() == ErrorKind::NotFound => KvmProbe::Missing,
            Err(e) => KvmProbe::Error(e.to_string()),
        }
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

pub fn parse_kernel_version(release: &str) -> Option<(u32, u32)> {
    let mut parts = release.trim().split(|c: char| !c.is_ascii_digit());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

pub fn cpu_virt_extension(cpuinfo: &str) -> Option<&'static str> {
    for line in cpuinfo.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        if key.trim() != "flags" {
            continue;
        }
        let flags: Vec<&str> = value.split_whitespace().collect();
        if flags.contains(&"vmx") {
            return Some("vmx");
        }
        if flags.contains(&"svm") {
            return Some("svm");
        }
    }
    None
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

pub fn probe() -> HostReport {
    probe_with(&RealHost, DEFAULT_KVM_DEVICE)
}

pub fn probe_with(env: &dyn HostEnv, kvm_path: &str) -> HostReport {
    let mut checks = Vec::new();
    let os_name = env.os();
    if os_name != "linux" {
        checks.push(
            Check::new("os", "Operating system", Level::Fail, os_name, NEEDED_CORE)
                .hint("Nimesh runs microVMs only on Linux hosts with KVM"),
        );
        checks.push(cpu_count_check(env));
        return HostReport { checks };
    }
    checks.push(Check::new("os", "Operating system", Level::Pass, "linux", NEEDED_CORE));
    checks.push(kernel_check(env));
    checks.push(cpu_check(env));
    kvm_checks(env, kvm_path, &mut checks);
    checks.push(cgroup_check(env));
    checks.push(userns_check(env));
    checks.push(seccomp_check(env));
    checks.push(privilege_check(env));
    checks.push(cpu_count_check(env));
    checks.push(memory_check(env));
    HostReport { checks }
}

fn kernel_check(env: &dyn HostEnv) -> Check {
    let raw = env.read("/proc/sys/kernel/osrelease").unwrap_or_default();
    match parse_kernel_version(&raw) {
        Some(v) if v >= (5, 10) => Check::new("kernel", "Kernel version", Level::Pass, raw.trim(), NEEDED_CORE),
        Some(v) if v >= (4, 11) => Check::new("kernel", "Kernel version", Level::Warn, raw.trim(), NEEDED_CORE)
            .hint("kernels before 5.10 are untested; snapshots may need newer KVM features"),
        Some(_) => Check::new("kernel", "Kernel version", Level::Fail, raw.trim(), NEEDED_CORE)
            .hint("Linux 4.11 or newer is required for KVM immediate exit"),
        None => Check::new("kernel", "Kernel version", Level::Warn, "unknown", NEEDED_CORE),
    }
}

fn cpu_check(env: &dyn HostEnv) -> Check {
    let cpuinfo = env.read("/proc/cpuinfo").unwrap_or_default();
    let model = cpu_model(&cpuinfo).unwrap_or_else(|| "unknown CPU".into());
    match cpu_virt_extension(&cpuinfo) {
        Some("vmx") => Check::new("cpu-virt", "CPU virtualization", Level::Pass, format!("Intel VT-x (vmx) on {model}"), NEEDED_CORE),
        Some(_) => Check::new("cpu-virt", "CPU virtualization", Level::Pass, format!("AMD-V (svm) on {model}"), NEEDED_CORE),
        None => Check::new("cpu-virt", "CPU virtualization", Level::Warn, format!("no vmx/svm flag on {model}"), NEEDED_CORE)
            .hint("fine if /dev/kvm works; otherwise enable VT-x/AMD-V or nested virtualization"),
    }
}

fn kvm_checks(env: &dyn HostEnv, path: &str, checks: &mut Vec<Check>) {
    if !env.exists(path) {
        checks.push(
            Check::new("kvm-device", "KVM device", Level::Fail, format!("{path} not found"), NEEDED_CORE)
                .hint("enable hardware virtualization (or nested virtualization for this VM) and load kvm_intel or kvm_amd"),
        );
        return;
    }
    let gid = env.owner_gid(path);
    let gid_text = gid.map(|g| format!(" (group id {g})")).unwrap_or_default();
    checks.push(Check::new("kvm-device", "KVM device", Level::Pass, format!("{path} present{gid_text}"), NEEDED_CORE));

    match env.probe_kvm(path) {
        KvmProbe::Missing => checks.push(Check::new("kvm-access", "KVM access", Level::Fail, format!("{path} disappeared"), NEEDED_CORE)),
        KvmProbe::Denied(msg) => {
            let in_group = match (gid, env.ids()) {
                (Some(g), Some(ids)) => ids.groups.contains(&g),
                _ => false,
            };
            let hint = if in_group {
                "you are in the device's group; log out and back in so the membership applies".to_string()
            } else {
                format!("add your user to the group that owns {path}{gid_text}, e.g. `sudo usermod -aG kvm $USER`, then log in again")
            };
            checks.push(Check::new("kvm-access", "KVM access", Level::Fail, format!("cannot open read/write: {msg}"), NEEDED_CORE).hint(hint));
        }
        KvmProbe::Error(msg) => checks.push(Check::new("kvm-access", "KVM access", Level::Fail, msg, NEEDED_CORE)),
        KvmProbe::Ready { api_version, vcpu_mmap_size, caps } => {
            checks.push(Check::new("kvm-access", "KVM access", Level::Pass, "read/write OK", NEEDED_CORE));
            let level = if api_version == KVM_API_VERSION { Level::Pass } else { Level::Fail };
            checks.push(Check::new("kvm-api", "KVM API version", level, format!("{api_version} (need {KVM_API_VERSION})"), NEEDED_CORE));
            let value = |c: u32| caps.iter().find(|(id, _)| *id == c).map(|(_, v)| *v).unwrap_or(0);
            let missing_required: Vec<&str> = REQUIRED_CAPS.iter().filter(|&&c| value(c) <= 0).map(|&c| cap::name(c)).collect();
            if missing_required.is_empty() {
                checks.push(Check::new("kvm-caps-core", "KVM core capabilities", Level::Pass, format!("{} present", REQUIRED_CAPS.len()), NEEDED_CORE));
            } else {
                checks.push(Check::new("kvm-caps-core", "KVM core capabilities", Level::Fail, format!("missing {}", missing_required.join(", ")), NEEDED_CORE)
                    .hint("use a newer Linux kernel"));
            }
            let missing_later: Vec<&str> = LATER_PHASE_CAPS.iter().filter(|&&c| value(c) <= 0).map(|&c| cap::name(c)).collect();
            if missing_later.is_empty() {
                checks.push(Check::new("kvm-caps-later", "KVM capabilities for later phases", Level::Pass, format!("{} present", LATER_PHASE_CAPS.len()), NEEDED_LINUX_BOOT));
            } else {
                checks.push(Check::new("kvm-caps-later", "KVM capabilities for later phases", Level::Warn, format!("missing {}", missing_later.join(", ")), NEEDED_LINUX_BOOT));
            }
            let recommended = value(cap::NR_VCPUS);
            let max = value(cap::MAX_VCPUS);
            checks.push(Check::new(
                "kvm-limits",
                "KVM limits",
                Level::Info,
                format!("vCPUs recommended {recommended}, max {max}; memory slots {}; kvm_run {vcpu_mmap_size} bytes", value(cap::NR_MEMSLOTS)),
                NEEDED_INFO,
            ));
        }
    }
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

fn seccomp_check(env: &dyn HostEnv) -> Check {
    let status = env.read("/proc/self/status").unwrap_or_default();
    match status_field(&status, "Seccomp") {
        Some(mode) => Check::new("seccomp", "seccomp filters", Level::Pass, format!("supported (current mode {mode})"), NEEDED_JAILER),
        None => Check::new("seccomp", "seccomp filters", Level::Warn, "not reported by the kernel", NEEDED_JAILER),
    }
}

fn privilege_check(env: &dyn HostEnv) -> Check {
    match env.ids() {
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

fn cpu_count_check(env: &dyn HostEnv) -> Check {
    Check::new("cpus", "Host CPUs", Level::Info, format!("{} available", env.cpus()), NEEDED_INFO)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeHost {
        os: &'static str,
        files: HashMap<&'static str, String>,
        kvm: KvmProbe,
        ids: Option<Ids>,
        gid: Option<u32>,
        sudo: bool,
    }

    impl FakeHost {
        fn healthy() -> FakeHost {
            let mut files = HashMap::new();
            files.insert("/proc/sys/kernel/osrelease", "6.8.0-45-generic\n".to_string());
            files.insert("/proc/cpuinfo", "model name\t: Test CPU\nflags\t\t: fpu vme svm lm\n".to_string());
            files.insert("/sys/fs/cgroup/cgroup.controllers", "cpuset cpu io memory pids\n".to_string());
            files.insert("/proc/sys/user/max_user_namespaces", "63000\n".to_string());
            files.insert("/proc/self/status", "Name:\tnimesh\nSeccomp:\t0\n".to_string());
            files.insert("/proc/meminfo", "MemTotal:       16384000 kB\nMemAvailable:   12000000 kB\n".to_string());
            files.insert("/dev/kvm", String::new());
            FakeHost {
                os: "linux",
                files,
                kvm: KvmProbe::Ready {
                    api_version: 12,
                    vcpu_mmap_size: 12288,
                    caps: cap::ALL.iter().map(|&(c, _)| (c, 1)).collect(),
                },
                ids: Some(Ids { uid: 1000, euid: 1000, groups: vec![1000, 108] }),
                gid: Some(108),
                sudo: false,
            }
        }
    }

    impl HostEnv for FakeHost {
        fn os(&self) -> String {
            self.os.to_string()
        }
        fn read(&self, path: &str) -> Option<String> {
            self.files.get(path).cloned()
        }
        fn exists(&self, path: &str) -> bool {
            self.files.contains_key(path)
        }
        fn owner_gid(&self, _path: &str) -> Option<u32> {
            self.gid
        }
        fn ids(&self) -> Option<Ids> {
            self.ids.clone()
        }
        fn probe_kvm(&self, _path: &str) -> KvmProbe {
            self.kvm.clone()
        }
        fn passwordless_sudo(&self) -> bool {
            self.sudo
        }
        fn cpus(&self) -> usize {
            4
        }
    }

    #[test]
    fn parses_kernel_versions() {
        assert_eq!(parse_kernel_version("6.6.87.2-microsoft-standard-WSL2"), Some((6, 6)));
        assert_eq!(parse_kernel_version("5.10.0\n"), Some((5, 10)));
        assert_eq!(parse_kernel_version("garbage"), None);
    }

    #[test]
    fn finds_virtualization_flags_and_model() {
        assert_eq!(cpu_virt_extension("flags : fpu vmx sse\n"), Some("vmx"));
        assert_eq!(cpu_virt_extension("flags : fpu svm\n"), Some("svm"));
        assert_eq!(cpu_virt_extension("flags : fpu vmxx\n"), None);
        assert_eq!(cpu_model("model name\t: AMD Ryzen 5\n").as_deref(), Some("AMD Ryzen 5"));
    }

    #[test]
    fn parses_meminfo_and_status() {
        assert_eq!(meminfo_kib("MemTotal:  2048 kB\n", "MemTotal"), Some(2048));
        assert_eq!(meminfo_kib("MemTotal:  2048 kB\n", "MemFree"), None);
        assert_eq!(status_field("Seccomp:\t2\n", "Seccomp").as_deref(), Some("2"));
    }

    #[test]
    fn healthy_host_is_ready() {
        let r = probe_with(&FakeHost::healthy(), "/dev/kvm");
        assert!(r.ready_for_vms(), "{:#?}", r.blocking());
        assert_eq!(r.find("kvm-api").unwrap().level, Level::Pass);
        assert_eq!(r.find("cpu-virt").unwrap().detail, "AMD-V (svm) on Test CPU");
        assert_eq!(r.find("memory").unwrap().detail, "16000 MiB total, 11718 MiB available");
        assert_eq!(r.find("privileges").unwrap().level, Level::Warn);
    }

    #[test]
    fn non_linux_host_is_not_ready() {
        let host = FakeHost { os: "windows", ..FakeHost::healthy() };
        let r = probe_with(&host, "/dev/kvm");
        assert!(!r.ready_for_vms());
        assert_eq!(r.blocking()[0].id, "os");
    }

    #[test]
    fn missing_device_blocks() {
        let mut host = FakeHost::healthy();
        host.files.remove("/dev/kvm");
        let r = probe_with(&host, "/dev/kvm");
        assert!(!r.ready_for_vms());
        assert_eq!(r.blocking()[0].id, "kvm-device");
        assert!(r.find("kvm-api").is_none());
    }

    #[test]
    fn permission_denied_suggests_group_membership() {
        let mut host = FakeHost::healthy();
        host.kvm = KvmProbe::Denied("Permission denied".into());
        host.ids = Some(Ids { uid: 1000, euid: 1000, groups: vec![1000] });
        let r = probe_with(&host, "/dev/kvm");
        let c = r.find("kvm-access").unwrap();
        assert_eq!(c.level, Level::Fail);
        assert!(c.hint.as_deref().unwrap().contains("usermod"));

        host.ids = Some(Ids { uid: 1000, euid: 1000, groups: vec![108] });
        let r = probe_with(&host, "/dev/kvm");
        assert!(r.find("kvm-access").unwrap().hint.as_deref().unwrap().contains("log out"));
    }

    #[test]
    fn missing_capabilities_split_core_and_later() {
        let mut host = FakeHost::healthy();
        host.kvm = KvmProbe::Ready {
            api_version: 12,
            vcpu_mmap_size: 12288,
            caps: cap::ALL
                .iter()
                .map(|&(c, _)| (c, if c == cap::XCRS { 0 } else { 1 }))
                .collect(),
        };
        let r = probe_with(&host, "/dev/kvm");
        assert!(r.ready_for_vms());
        assert_eq!(r.find("kvm-caps-later").unwrap().level, Level::Warn);

        host.kvm = KvmProbe::Ready {
            api_version: 12,
            vcpu_mmap_size: 12288,
            caps: cap::ALL
                .iter()
                .map(|&(c, _)| (c, if c == cap::IMMEDIATE_EXIT { 0 } else { 1 }))
                .collect(),
        };
        let r = probe_with(&host, "/dev/kvm");
        assert!(!r.ready_for_vms());
        assert!(r.find("kvm-caps-core").unwrap().detail.contains("IMMEDIATE_EXIT"));
    }

    #[test]
    fn wrong_api_version_blocks() {
        let mut host = FakeHost::healthy();
        host.kvm = KvmProbe::Ready { api_version: 11, vcpu_mmap_size: 0, caps: vec![] };
        assert!(!probe_with(&host, "/dev/kvm").ready_for_vms());
    }

    #[test]
    fn root_or_sudo_passes_privilege_check() {
        let mut host = FakeHost::healthy();
        host.sudo = true;
        assert_eq!(probe_with(&host, "/dev/kvm").find("privileges").unwrap().level, Level::Pass);
        host.sudo = false;
        host.ids = Some(Ids { uid: 0, euid: 0, groups: vec![] });
        assert_eq!(probe_with(&host, "/dev/kvm").find("privileges").unwrap().level, Level::Pass);
    }

    #[test]
    fn jailer_problems_are_warnings_not_blockers() {
        let mut host = FakeHost::healthy();
        host.files.remove("/sys/fs/cgroup/cgroup.controllers");
        host.files.insert("/proc/sys/kernel/unprivileged_userns_clone", "0\n".into());
        let r = probe_with(&host, "/dev/kvm");
        assert!(r.ready_for_vms());
        assert_eq!(r.find("cgroup-v2").unwrap().level, Level::Warn);
        assert_eq!(r.find("userns").unwrap().level, Level::Warn);
        assert!(r.warnings().len() >= 3);
    }

    #[test]
    fn old_kernel_blocks() {
        let mut host = FakeHost::healthy();
        host.files.insert("/proc/sys/kernel/osrelease", "4.4.0\n".into());
        let r = probe_with(&host, "/dev/kvm");
        assert!(!r.ready_for_vms());
        assert_eq!(r.blocking()[0].id, "kernel");
    }
}
