mod args;
mod bench;
mod doctor;
mod json;
mod run;
mod stats;

const USAGE: &str = "\
nimesh - microVM sandbox

usage:
  nimesh doctor   [--json] [--kvm-device PATH]
  nimesh run-test [--guest NAME] [--mem-mib N] [--timeout-ms N] [--input TEXT] [--json] [--quiet]
  nimesh bench    [--iterations N] [--warmup N] [--mem-mib N] [--guest NAME] [--json]
  nimesh version
  nimesh help

test guests: hello, exit:<0-255>, halt, echo, mmio, spin, poke

exit codes: 0 ok, 1 host or KVM error, 2 usage error, 3 guest failed or timed out,
            4 benchmark missed the start-up target
";

fn dispatch(argv: &[String]) -> i32 {
    match argv.first().map(String::as_str) {
        None | Some("help") | Some("--help") | Some("-h") => {
            print!("{USAGE}");
            0
        }
        Some("version") | Some("--version") | Some("-V") => {
            println!("nimesh {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("doctor") => doctor::main(&argv[1..]),
        Some("run-test") => run::main(&argv[1..]),
        Some("bench") => bench::main(&argv[1..]),
        Some(other) => {
            eprintln!("error: unknown command '{other}'\n");
            eprint!("{USAGE}");
            2
        }
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(dispatch(&argv));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_version_and_unknown_commands() {
        assert_eq!(dispatch(&[]), 0);
        assert_eq!(dispatch(&["version".to_string()]), 0);
        assert_eq!(dispatch(&["frobnicate".to_string()]), 2);
        assert_eq!(dispatch(&["run-test".to_string(), "--bogus".to_string()]), 2);
        assert_eq!(dispatch(&["bench".to_string(), "--iterations".to_string(), "0".to_string()]), 2);
    }
}
