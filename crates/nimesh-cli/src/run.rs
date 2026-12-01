use crate::args;
use crate::json::Json;
use nimesh_vmm::devices::probe::MmioProbe;
use nimesh_vmm::guests::{TestGuest, TEST_MMIO_BASE, TEST_MMIO_LEN};
use nimesh_vmm::machine::{Machine, MachineConfig, RunReport};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const MMIO_PROBE_REPLY: u8 = b'N';

pub struct Options {
    pub guest: TestGuest,
    pub config: MachineConfig,
}

pub fn options(parsed: &args::Parsed, console: bool) -> Result<Options, String> {
    let name = parsed.value("guest").unwrap_or("hello");
    let guest = TestGuest::parse(name).ok_or_else(|| {
        format!("unknown guest '{name}'; choose one of: {}", TestGuest::NAMES.join(", "))
    })?;
    let mem_mib: u64 = parsed.number("mem-mib")?.unwrap_or(2);
    let timeout_ms: u64 = parsed.number("timeout-ms")?.unwrap_or(5000);
    let input = parsed.value("input").unwrap_or("").replace("\\n", "\n");
    Ok(Options {
        guest,
        config: MachineConfig {
            memory_bytes: mem_mib << 20,
            timeout: if timeout_ms == 0 { None } else { Some(Duration::from_millis(timeout_ms)) },
            serial_input: input.into_bytes(),
            console,
            kvm_device: parsed.value("kvm-device").unwrap_or(nimesh_vmm::kvm::DEFAULT_KVM_DEVICE).to_string(),
            ..MachineConfig::default()
        },
    })
}

pub fn boot(guest: TestGuest, config: MachineConfig) -> Result<RunReport, String> {
    let image = guest.image().map_err(|e| e.to_string())?;
    let mut machine = Machine::new(config).map_err(|e| e.to_string())?;
    if guest == TestGuest::Mmio {
        machine
            .add_mmio_device(TEST_MMIO_BASE, TEST_MMIO_LEN, Arc::new(Mutex::new(MmioProbe::new(MMIO_PROBE_REPLY))))
            .map_err(|e| e.to_string())?;
    }
    machine.load(&image).map_err(|e| e.to_string())?;
    machine.run().map_err(|e| e.to_string())
}

pub fn main(argv: &[String]) -> i32 {
    let parsed = match args::parse(argv, &["guest", "mem-mib", "timeout-ms", "input", "kvm-device"], &["json", "quiet"]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let json = parsed.switch("json");
    let console = !json && !parsed.switch("quiet");
    let opts = match options(&parsed, console) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let report = match boot(opts.guest, opts.config) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            eprintln!("hint: run `nimesh doctor` to check this host");
            return 1;
        }
    };
    if json {
        println!("{}", to_json(&opts.guest, &report));
    } else {
        print!("{}", render(&opts.guest, &report, console));
    }
    if report.exit.is_success() {
        0
    } else {
        3
    }
}

fn ms(d: Duration) -> String {
    format!("{:.3} ms", d.as_secs_f64() * 1000.0)
}

pub fn render(guest: &TestGuest, report: &RunReport, console_shown: bool) -> String {
    let mut out = String::new();
    if !console_shown && !report.serial.is_empty() {
        out.push_str(&report.serial_text());
    }
    if !report.serial.is_empty() && !report.serial.ends_with(b"\n") {
        out.push('\n');
    }
    let t = &report.timings;
    let e = &report.exits;
    out.push_str(&format!("--- guest '{}' {}\n", guest.name(), report.exit.describe()));
    out.push_str(&format!(
        "    start-up: open KVM {}, memory {}, VM {}, vCPU {}, load {}\n",
        ms(t.open_kvm),
        ms(t.alloc_memory),
        ms(t.create_vm),
        ms(t.create_vcpu),
        ms(t.load_guest)
    ));
    out.push_str(&format!(
        "    first guest exit after {}, run {}, total {}\n",
        t.to_first_exit.map(ms).unwrap_or_else(|| "n/a".into()),
        ms(t.run),
        ms(t.total)
    ));
    out.push_str(&format!(
        "    exits: io-out {}, io-in {}, mmio-read {}, mmio-write {}, hlt {}, kicks {}, unhandled {}\n",
        e.io_out, e.io_in, e.mmio_read, e.mmio_write, e.hlt, e.interrupted, e.unhandled
    ));
    if report.serial_dropped > 0 {
        out.push_str(&format!("    serial output truncated: {} bytes dropped\n", report.serial_dropped));
    }
    out
}

pub fn to_json(guest: &TestGuest, report: &RunReport) -> Json {
    let t = &report.timings;
    let e = &report.exits;
    let exit_code = match report.exit {
        nimesh_vmm::machine::GuestExit::ExitCode(c) => Json::Int(c as i64),
        _ => Json::Null,
    };
    Json::obj(vec![
        ("guest", Json::str(guest.name())),
        ("exit", Json::str(report.exit.describe())),
        ("exit_code", exit_code),
        ("success", Json::Bool(report.exit.is_success())),
        ("serial", Json::str(report.serial_text())),
        ("serial_dropped", Json::Int(report.serial_dropped as i64)),
        (
            "timings_ms",
            Json::obj(vec![
                ("open_kvm", Json::ms(t.open_kvm)),
                ("alloc_memory", Json::ms(t.alloc_memory)),
                ("create_vm", Json::ms(t.create_vm)),
                ("create_vcpu", Json::ms(t.create_vcpu)),
                ("load_guest", Json::ms(t.load_guest)),
                ("to_first_exit", Json::opt_ms(t.to_first_exit)),
                ("run", Json::ms(t.run)),
                ("total", Json::ms(t.total)),
            ]),
        ),
        (
            "exits",
            Json::obj(vec![
                ("io_out", Json::Int(e.io_out as i64)),
                ("io_in", Json::Int(e.io_in as i64)),
                ("mmio_read", Json::Int(e.mmio_read as i64)),
                ("mmio_write", Json::Int(e.mmio_write as i64)),
                ("hlt", Json::Int(e.hlt as i64)),
                ("interrupted", Json::Int(e.interrupted as i64)),
                ("unhandled", Json::Int(e.unhandled as i64)),
            ]),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use nimesh_vmm::machine::{ExitCounts, GuestExit, Timings};

    fn argv(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    fn parse(s: &[&str]) -> args::Parsed {
        args::parse(&argv(s), &["guest", "mem-mib", "timeout-ms", "input", "kvm-device"], &["json", "quiet"]).unwrap()
    }

    #[test]
    fn builds_options_from_flags() {
        let o = options(&parse(&["--guest", "echo", "--mem-mib", "8", "--timeout-ms", "0", "--input", "a\\nb"]), false).unwrap();
        assert_eq!(o.guest, TestGuest::Echo);
        assert_eq!(o.config.memory_bytes, 8 << 20);
        assert_eq!(o.config.timeout, None);
        assert_eq!(o.config.serial_input, b"a\nb");
        let d = options(&parse(&[]), true).unwrap();
        assert_eq!(d.guest, TestGuest::Hello);
        assert_eq!(d.config.timeout, Some(Duration::from_secs(5)));
        assert!(d.config.console);
        assert!(options(&parse(&["--guest", "bogus"]), false).is_err());
    }

    #[test]
    fn renders_reports() {
        let report = RunReport {
            exit: GuestExit::ExitCode(0),
            serial: b"hi".to_vec(),
            serial_dropped: 0,
            timings: Timings { to_first_exit: Some(Duration::from_micros(2500)), ..Timings::default() },
            exits: ExitCounts { io_out: 3, ..ExitCounts::default() },
        };
        let text = render(&TestGuest::Hello, &report, false);
        assert!(text.starts_with("hi\n--- guest 'hello' exit code 0\n"));
        assert!(text.contains("first guest exit after 2.500 ms"));
        let json = to_json(&TestGuest::Hello, &report).to_string();
        assert!(json.contains(r#""exit_code":0"#));
        assert!(json.contains(r#""to_first_exit":2.5"#));
        assert!(json.contains(r#""io_out":3"#));
    }
}
