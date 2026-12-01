use std::collections::{HashMap, HashSet};
use std::str::FromStr;

#[derive(Debug, Default)]
pub struct Parsed {
    values: HashMap<String, String>,
    switches: HashSet<String>,
}

impl Parsed {
    pub fn switch(&self, name: &str) -> bool {
        self.switches.contains(name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn number<T: FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(v) => v
                .parse::<T>()
                .map(Some)
                .map_err(|_| format!("--{name} expects a number, got '{v}'")),
        }
    }
}

pub fn parse(argv: &[String], value_flags: &[&str], switch_flags: &[&str]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        let Some(body) = arg.strip_prefix("--") else {
            return Err(format!("unexpected argument '{arg}'"));
        };
        let (name, inline) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (body, None),
        };
        if switch_flags.contains(&name) {
            if inline.is_some() {
                return Err(format!("--{name} does not take a value"));
            }
            parsed.switches.insert(name.to_string());
        } else if value_flags.contains(&name) {
            let value = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    argv.get(i).cloned().ok_or_else(|| format!("--{name} needs a value"))?
                }
            };
            parsed.values.insert(name.to_string(), value);
        } else {
            return Err(format!("unknown option --{name}"));
        }
        i += 1;
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_values_and_switches() {
        let p = parse(&argv(&["--guest", "echo", "--mem-mib=4", "--json"]), &["guest", "mem-mib"], &["json"]).unwrap();
        assert_eq!(p.value("guest"), Some("echo"));
        assert_eq!(p.number::<u64>("mem-mib").unwrap(), Some(4));
        assert!(p.switch("json"));
        assert!(!p.switch("quiet"));
        assert_eq!(p.value("missing"), None);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&argv(&["--nope"]), &[], &[]).is_err());
        assert!(parse(&argv(&["stray"]), &[], &[]).is_err());
        assert!(parse(&argv(&["--guest"]), &["guest"], &[]).is_err());
        assert!(parse(&argv(&["--json=1"]), &[], &["json"]).is_err());
        let p = parse(&argv(&["--n", "x"]), &["n"], &[]).unwrap();
        assert!(p.number::<u32>("n").is_err());
    }
}
