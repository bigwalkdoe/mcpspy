//! Shared CLI helpers (binary-only): path expansion, duration parsing, formatting.

use anyhow::{Result, bail};

/// Expand a leading `~` in a path to the user's home directory.
pub fn expand_tilde(path: &str) -> String {
    if path == "~" {
        return std::env::var("HOME").unwrap_or_else(|_| "~".to_string());
    }
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var("HOME").unwrap_or_else(|_| "~".to_string());
        return format!("{home}/{rest}");
    }
    path.to_string()
}

/// Parse a human duration into milliseconds.
///
/// Accepts one or more `<number><unit>` segments (`24h`, `500ms`,
/// `1h30m`, `1w2d3h4m5s`), optionally separated by whitespace.
pub fn parse_duration_ms(s: &str) -> Result<i64> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut total: i64 = 0;
    let mut segments = 0;

    while i < bytes.len() {
        // Skip whitespace between segments.
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i == bytes.len() {
            break;
        }

        // Read the numeric part.
        let num_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == num_start {
            bail!("duration missing number at position {num_start}: {s}");
        }
        let value: i64 = s[num_start..i].parse()?;

        // Read the unit (longest match first: "ms" before "m"/"s").
        let rest = &s[i..];
        let mut chars = rest.chars();
        let first = match chars.next() {
            Some(c) if c.is_ascii() => c.to_ascii_lowercase(),
            Some(_) => bail!("unknown duration unit in {rest}"),
            None => bail!("duration missing unit at position {i}: {s}"),
        };
        let second = chars
            .next()
            .filter(|c| c.is_ascii())
            .map(|c| c.to_ascii_lowercase());
        let (mult, consumed) = if first == 'm' && second == Some('s') {
            (1, 2)
        } else {
            let mult = match first {
                's' => 1_000,
                'm' => 60_000,
                'h' => 3_600_000,
                'd' => 86_400_000,
                'w' => 604_800_000,
                other => bail!("unknown duration unit: {other}"),
            };
            (mult, 1)
        };
        i += consumed;

        total = total
            .checked_add(
                value
                    .checked_mul(mult)
                    .ok_or_else(|| anyhow::anyhow!("duration too large: {s}"))?,
            )
            .ok_or_else(|| anyhow::anyhow!("duration too large: {s}"))?;
        segments += 1;
    }

    if segments == 0 {
        bail!("empty duration: {s}");
    }
    Ok(total)
}

/// Compact token count: 999 -> "999", 1000 -> "1.0k", 12345 -> "12.3k".
pub fn format_token_count(n: i64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    if n < 1_000_000 {
        return format!("{:.1}k", n as f64 / 1_000.0);
    }
    format!("{:.1}M", n as f64 / 1_000_000.0)
}

/// Compact duration: 0.5 -> "0.50ms", 12.34 -> "12.34ms", 1234 -> "1.23s".
pub fn format_duration_ms(ms: f64) -> String {
    if ms < 1_000.0 {
        format!("{ms:.2}ms")
    } else {
        format!("{:.2}s", ms / 1_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_replaces_leading_tilde() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(expand_tilde("~/a/b"), format!("{home}/a/b"));
        assert_eq!(expand_tilde("~"), home);
    }

    #[test]
    fn expand_tilde_leaves_absolute_paths_untouched() {
        assert_eq!(expand_tilde("/tmp/x.db"), "/tmp/x.db");
        assert_eq!(expand_tilde("relative/path"), "relative/path");
    }

    #[test]
    fn parse_duration_units() {
        assert_eq!(parse_duration_ms("24h").unwrap(), 86_400_000);
        assert_eq!(parse_duration_ms("7d").unwrap(), 604_800_000);
        assert_eq!(parse_duration_ms("30m").unwrap(), 1_800_000);
        assert_eq!(parse_duration_ms("1w").unwrap(), 604_800_000);
        assert_eq!(parse_duration_ms("500ms").unwrap(), 500);
        assert_eq!(parse_duration_ms("90s").unwrap(), 90_000);
    }

    #[test]
    fn parse_duration_rejects_garbage() {
        assert!(parse_duration_ms("abc").is_err());
        assert!(parse_duration_ms("24").is_err());
        assert!(parse_duration_ms("").is_err());
    }

    #[test]
    fn parse_duration_compounds_units() {
        assert_eq!(parse_duration_ms("1h30m").unwrap(), 5_400_000);
        assert_eq!(parse_duration_ms("2d12h").unwrap(), 216_000_000);
        assert_eq!(
            parse_duration_ms("1w2d3h4m5s").unwrap(),
            604_800_000 + 172_800_000 + 10_800_000 + 240_000 + 5_000
        );
        assert_eq!(parse_duration_ms("1h 30m").unwrap(), 5_400_000);
    }

    #[test]
    fn parse_duration_rejects_malformed_compounds() {
        assert!(parse_duration_ms("h30m").is_err());
        assert!(parse_duration_ms("1h30").is_err());
        assert!(parse_duration_ms("1x30m").is_err());
        assert!(parse_duration_ms("1é").is_err());
    }

    #[test]
    fn format_token_count_compacts_thousands() {
        assert_eq!(format_token_count(0), "0");
        assert_eq!(format_token_count(999), "999");
        assert_eq!(format_token_count(1000), "1.0k");
        assert_eq!(format_token_count(12345), "12.3k");
        assert_eq!(format_token_count(1_200_000), "1.2M");
    }

    #[test]
    fn format_duration_ms_scales_units() {
        assert_eq!(format_duration_ms(0.5), "0.50ms");
        assert_eq!(format_duration_ms(12.34), "12.34ms");
        assert_eq!(format_duration_ms(1234.0), "1.23s");
    }
}
