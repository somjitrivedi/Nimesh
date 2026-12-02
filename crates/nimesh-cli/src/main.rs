use nimesh_cli::doctor;

const USAGE: &str = "\
nimesh - microVM sandbox

usage:
  nimesh doctor   [--json]
  nimesh version
  nimesh help

exit codes: 0 ok, 2 usage error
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

    fn argv(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn help_version_and_unknown_commands() {
        assert_eq!(dispatch(&[]), 0);
        assert_eq!(dispatch(&argv(&["version"])), 0);
        assert_eq!(dispatch(&argv(&["frobnicate"])), 2);
        assert_eq!(dispatch(&argv(&["run-test"])), 2);
        assert_eq!(dispatch(&argv(&["doctor", "--kvm-device", "/dev/kvm"])), 2);
    }
}
