use crate::args;
use crate::json::Json;
use nimesh_vmm::host::{self, HostReport, NEEDED_INFO};

pub fn main(argv: &[String]) -> i32 {
    let parsed = match args::parse(argv, &[], &["json"]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let report = host::probe();
    if parsed.switch("json") {
        println!("{}", to_json(&report));
    } else {
        print!("{}", render(&report));
    }
    0
}

pub fn render(report: &HostReport) -> String {
    let mut out = String::from("Nimesh doctor - host report\n\n");
    for c in &report.checks {
        out.push_str(&format!("  [{}] {:<20} {}\n", c.level.label(), c.title, c.detail));
        if c.level == host::Level::Warn && c.needed_for != NEEDED_INFO {
            out.push_str(&format!("         needed for: {}\n", c.needed_for));
        }
        if let Some(hint) = &c.hint {
            out.push_str(&format!("         hint: {hint}\n"));
        }
    }
    out.push_str("\nNimesh needs no hardware virtualization.\n");
    let warnings = report.warnings().len();
    if warnings > 0 {
        out.push_str(&format!("{warnings} warning(s) affect later phases; see above.\n"));
    }
    out
}

pub fn to_json(report: &HostReport) -> Json {
    Json::obj(vec![(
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
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_text_and_json() {
        let report = host::probe();
        let text = render(&report);
        assert!(text.contains("Operating system"));
        assert!(text.contains("needs no hardware virtualization"));
        assert!(!text.contains("KVM"));
        let json = to_json(&report).to_string();
        assert!(json.starts_with(r#"{"checks":[{"id":"os""#));
    }
}
