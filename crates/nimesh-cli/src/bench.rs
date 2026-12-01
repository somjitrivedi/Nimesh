use crate::args;
use crate::json::Json;
use crate::run::boot;
use crate::stats::{summarize, Summary};
use nimesh_vmm::guests::TestGuest;
use nimesh_vmm::machine::{MachineConfig, Timings};
use std::time::Duration;

pub const START_TARGET: Duration = Duration::from_millis(200);

struct Stage {
    name: &'static str,
    pick: fn(&Timings) -> Duration,
}

const STAGES: &[Stage] = &[
    Stage { name: "open_kvm", pick: |t| t.open_kvm },
    Stage { name: "alloc_memory", pick: |t| t.alloc_memory },
    Stage { name: "create_vm", pick: |t| t.create_vm },
    Stage { name: "create_vcpu", pick: |t| t.create_vcpu },
    Stage { name: "load_guest", pick: |t| t.load_guest },
    Stage { name: "to_first_exit", pick: |t| t.to_first_exit.unwrap_or_default() },
    Stage { name: "total", pick: |t| t.total },
];

pub fn main(argv: &[String]) -> i32 {
    let parsed = match args::parse(argv, &["iterations", "warmup", "mem-mib", "guest", "kvm-device"], &["json"]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let settings = (|| -> Result<(usize, usize, u64, TestGuest), String> {
        let iterations: usize = parsed.number("iterations")?.unwrap_or(50);
        let warmup: usize = parsed.number("warmup")?.unwrap_or(2);
        let mem_mib: u64 = parsed.number("mem-mib")?.unwrap_or(2);
        let name = parsed.value("guest").unwrap_or("hello");
        let guest = match TestGuest::parse(name) {
            Some(TestGuest::Spin) | Some(TestGuest::Echo) | None => {
                return Err(format!("guest '{name}' cannot be benchmarked; use hello, halt, exit:<n> or poke"))
            }
            Some(g) => g,
        };
        if iterations == 0 {
            return Err("--iterations must be at least 1".into());
        }
        Ok((iterations, warmup, mem_mib, guest))
    })();
    let (iterations, warmup, mem_mib, guest) = match settings {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let config = MachineConfig {
        memory_bytes: mem_mib << 20,
        kvm_device: parsed.value("kvm-device").unwrap_or(nimesh_vmm::kvm::DEFAULT_KVM_DEVICE).to_string(),
        ..MachineConfig::default()
    };

    let mut samples: Vec<Timings> = Vec::with_capacity(iterations);
    for i in 0..warmup + iterations {
        match boot(guest, config.clone()) {
            Ok(r) if r.exit.is_success() => {
                if i >= warmup {
                    samples.push(r.timings);
                }
            }
            Ok(r) => {
                eprintln!("error: iteration {i} ended with {}", r.exit.describe());
                return 3;
            }
            Err(e) => {
                eprintln!("error: {e}");
                eprintln!("hint: run `nimesh doctor` to check this host");
                return 1;
            }
        }
    }

    let summaries: Vec<(&str, Summary)> = STAGES
        .iter()
        .map(|s| {
            let values: Vec<Duration> = samples.iter().map(s.pick).collect();
            (s.name, summarize(&values).expect("at least one sample"))
        })
        .collect();
    let first_exit = &summaries.iter().find(|(n, _)| *n == "to_first_exit").expect("stage").1;
    let meets_target = first_exit.p95 < START_TARGET;

    if parsed.switch("json") {
        println!("{}", to_json(guest, mem_mib, iterations, warmup, &summaries, meets_target));
    } else {
        print!("{}", render(guest, mem_mib, iterations, warmup, &summaries, first_exit, meets_target));
    }
    if meets_target {
        0
    } else {
        4
    }
}

fn ms(d: Duration) -> String {
    format!("{:.3}", d.as_secs_f64() * 1000.0)
}

fn render(
    guest: TestGuest,
    mem_mib: u64,
    iterations: usize,
    warmup: usize,
    summaries: &[(&str, Summary)],
    first_exit: &Summary,
    meets_target: bool,
) -> String {
    let mut out = format!(
        "Nimesh start-up benchmark: guest={}, memory={} MiB, iterations={} (+{} warm-up)\n\n",
        guest.name(),
        mem_mib,
        iterations,
        warmup
    );
    out.push_str(&format!(
        "{:<15} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}\n",
        "stage (ms)", "min", "p50", "p95", "p99", "max", "mean"
    ));
    for (name, s) in summaries {
        out.push_str(&format!(
            "{:<15} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}\n",
            name,
            ms(s.min),
            ms(s.p50),
            ms(s.p95),
            ms(s.p99),
            ms(s.max),
            ms(s.mean)
        ));
    }
    out.push_str(&format!(
        "\nTarget: first guest exit under {} ms at p95 -> {} (p95 {} ms)\n",
        START_TARGET.as_millis(),
        if meets_target { "PASS" } else { "FAIL" },
        ms(first_exit.p95)
    ));
    out
}

fn to_json(
    guest: TestGuest,
    mem_mib: u64,
    iterations: usize,
    warmup: usize,
    summaries: &[(&str, Summary)],
    meets_target: bool,
) -> Json {
    Json::obj(vec![
        ("guest", Json::str(guest.name())),
        ("memory_mib", Json::Int(mem_mib as i64)),
        ("iterations", Json::Int(iterations as i64)),
        ("warmup", Json::Int(warmup as i64)),
        ("target_ms", Json::Int(START_TARGET.as_millis() as i64)),
        ("meets_target", Json::Bool(meets_target)),
        (
            "stages_ms",
            Json::Obj(
                summaries
                    .iter()
                    .map(|(name, s)| {
                        (
                            name.to_string(),
                            Json::obj(vec![
                                ("min", Json::ms(s.min)),
                                ("p50", Json::ms(s.p50)),
                                ("p95", Json::ms(s.p95)),
                                ("p99", Json::ms(s.p99)),
                                ("max", Json::ms(s.max)),
                                ("mean", Json::ms(s.mean)),
                            ]),
                        )
                    })
                    .collect(),
            ),
        ),
    ])
}
