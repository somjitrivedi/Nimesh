use crate::args;
use crate::json::Json;
use nimesh_vmm::host::{self, HostReport, Level, RealHost, NEEDED_INFO};
use nimesh_vmm::kvm::DEFAULT_KVM_DEVICE;

pub fn main(argv: &[String]) -> i32 {
    let parsed = match args::parse(argv, &["kvm-device"], &["json"]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let path = parsed.value("kvm-device").unwrap_or(DEFAULT_KVM_DEVICE);
    let report = host::probe_with(&RealHost, path);
    if parsed.switch("json") {
        println!("{}", to_json(&report));
    } else {
        print!("{}", render(&report));
    }
    if report.ready_for_vms() {
        0
    } else {
        1
    }
}

pub fn render(report: &HostReport) -> String {
    let mut out = String::from("Nimesh doctor - host readiness for microVMs\n\n");
    for c in &report.checks {
        out.push_str(&format!("  [{}] {:<34} {}\n", c.level.label(), c.title, c.detail));
        if c.level != Level::Pass && c.needed_for != NEEDED_INFO {
            out.push_str(&format!("         needed for: {}\n", c.needed_for));
        }
        if let Some(hint) = &c.hint {
            out.push_str(&format!("         hint: {hint}\n"));
        }
    }
    out.push('\n');
    let blocking = report.blocking();
    if blocking.is_empty() {
        out.push_str("Verdict: READY - this host can run Nimesh microVMs.\n");
    } else {
        let titles: Vec<&str> = blocking.iter().map(|c| c.title).collect();
        out.push_str(&format!(
            "Verdict: NOT READY - {} blocking problem(s): {}.\n",
            blocking.len(),
            titles.join(", ")
        ));
    }
    let warnings = report.warnings().len();
    if warnings > 0 {
        out.push_str(&format!("{warnings} warning(s) affect later phases; see above.\n"));
    }
    out
}

pub fn to_json(report: &HostReport) -> Json {
    Json::obj(vec![
        ("ready", Json::Bool(report.ready_for_vms())),
        (
            "checks",
            Json::Arr(
                report
                    .checks
                    .iter()
                    .map(|c| {
                        Json::obj(vec![
                            ("id", Json::str(c.id)),
                            ("title", Json::str(c.title)),
                            ("level", Json::str(c.level.label())),
                            ("detail", Json::str(c.detail.clone())),
                            ("needed_for", Json::str(c.needed_for)),
                            ("hint", c.hint.clone().map(Json::Str).unwrap_or(Json::Null)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}
