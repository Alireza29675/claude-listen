//! Splits claude-listen's own `--listen-*` flags from the ones meant for claude.

use std::time::Duration;

pub const DEFAULT_TTL: Duration = Duration::from_secs(2 * 3600);
pub const DEFAULT_MAX_BODY: usize = 64 * 1024;
const MIN_TTL: Duration = Duration::from_secs(60);
const MAX_BODY_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub struct Options {
    /// `None` means the key never expires.
    pub ttl: Option<Duration>,
    pub port: u16,
    pub max_body: usize,
    pub allow_unattended: bool,
    pub help: bool,
    pub version: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ttl: Some(DEFAULT_TTL),
            port: 0,
            max_body: DEFAULT_MAX_BODY,
            allow_unattended: false,
            help: false,
            version: false,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Split {
    pub options: Options,
    pub claude_args: Vec<String>,
}

pub fn split(args: Vec<String>) -> Result<Split, String> {
    let mut options = Options::default();
    let mut claude_args = Vec::new();
    let mut args = args.into_iter();

    while let Some(arg) = args.next() {
        // Everything after `--` belongs to claude, untouched.
        if arg == "--" {
            claude_args.push(arg);
            claude_args.extend(args.by_ref());
            break;
        }
        let Some(flag) = arg.strip_prefix("--listen-") else {
            claude_args.push(arg);
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (flag.to_owned(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| args.next())
                .ok_or(format!("--listen-{name} needs a value"))
        };
        match name.as_str() {
            "ttl" => options.ttl = parse_ttl(&value()?)?,
            "port" => {
                options.port = value()?
                    .parse()
                    .map_err(|_| "--listen-port must be a port number".to_owned())?
            }
            "max-body" => options.max_body = parse_size(&value()?)?,
            "allow-unattended" => options.allow_unattended = true,
            "help" => options.help = true,
            "version" => options.version = true,
            _ => {
                return Err(format!(
                    "unknown option --listen-{name}. See claude-listen --listen-help"
                ));
            }
        }
    }
    Ok(Split { options, claude_args })
}

/// `0` means no expiry. Anything else must be at least a minute.
pub fn parse_ttl(text: &str) -> Result<Option<Duration>, String> {
    if text == "0" {
        return Ok(None);
    }
    let ttl = parse_duration(text).ok_or("--listen-ttl takes a duration like 30m, 2h or 1h30m, or 0 for no expiry")?;
    if ttl < MIN_TTL {
        return Err("--listen-ttl must be 0 or at least 1m".to_owned());
    }
    Ok(Some(ttl))
}

/// `2h`, `30m`, `90s`, `1h30m`.
fn parse_duration(text: &str) -> Option<Duration> {
    let mut total = 0u64;
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let n: u64 = number.parse().ok()?;
        total = total.checked_add(n.checked_mul(unit)?)?;
        number.clear();
    }
    (number.is_empty() && total > 0).then(|| Duration::from_secs(total))
}

/// `64KB`, `1MB`, `65536`.
pub fn parse_size(text: &str) -> Result<usize, String> {
    let error = || format!("--listen-max-body takes a size from 1KB to 4MB, like 64KB or 1MB, not `{text}`");
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    let multiplier = match text[digits.len()..].to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        _ => return Err(error()),
    };
    let size = digits
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .ok_or_else(error)?;
    if !(1024..=MAX_BODY_LIMIT).contains(&size) {
        return Err(error());
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn passes_claude_args_through_in_order() {
        let split = split(args(&["--resume", "--model", "opus", "fix the bug"])).unwrap();
        assert_eq!(split.claude_args, args(&["--resume", "--model", "opus", "fix the bug"]));
        assert_eq!(split.options, Options::default());
    }

    #[test]
    fn takes_its_own_flags_out() {
        let split = split(args(&[
            "-c",
            "--listen-ttl",
            "30m",
            "--listen-port=8788",
            "--listen-max-body",
            "1MB",
        ]))
        .unwrap();
        assert_eq!(split.claude_args, args(&["-c"]));
        assert_eq!(split.options.ttl, Some(Duration::from_secs(1800)));
        assert_eq!(split.options.port, 8788);
        assert_eq!(split.options.max_body, 1024 * 1024);
    }

    #[test]
    fn leaves_everything_after_double_dash_alone() {
        let split = split(args(&["--model", "opus", "--", "--listen-ttl", "0"])).unwrap();
        assert_eq!(split.claude_args, args(&["--model", "opus", "--", "--listen-ttl", "0"]));
        assert_eq!(split.options.ttl, Some(DEFAULT_TTL));
    }

    #[test]
    fn rejects_unknown_and_incomplete_flags() {
        assert!(
            split(args(&["--listen-nope"]))
                .unwrap_err()
                .contains("unknown option --listen-nope")
        );
        assert_eq!(
            split(args(&["--listen-ttl"])).unwrap_err(),
            "--listen-ttl needs a value"
        );
    }

    #[test]
    fn parses_ttls() {
        assert_eq!(parse_ttl("0"), Ok(None));
        assert_eq!(parse_ttl("2h"), Ok(Some(Duration::from_secs(7200))));
        assert_eq!(parse_ttl("1h30m"), Ok(Some(Duration::from_secs(5400))));
        assert_eq!(parse_ttl("90s"), Ok(Some(Duration::from_secs(90))));
        assert!(parse_ttl("30s").is_err());
        assert!(parse_ttl("2").is_err());
        assert!(parse_ttl("2d").is_err());
        assert!(parse_ttl("").is_err());
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("64KB"), Ok(65536));
        assert_eq!(parse_size("64k"), Ok(65536));
        assert_eq!(parse_size("1MB"), Ok(1048576));
        assert_eq!(parse_size("2048"), Ok(2048));
        assert!(parse_size("10b").is_err());
        assert!(parse_size("5MB").is_err());
        assert!(parse_size("lots").is_err());
    }
}
