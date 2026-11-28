//! Secret redaction for stored payload previews.
//!
//! Scrubs Bearer tokens, API keys (`sk-...`, `ghp_...`, `AKIA...`),
//! and database credentials before persisting payload previews in SQLite.

use regex::Regex;
use std::sync::OnceLock;

/// Redacts secrets from a string, returning a sanitized version safe for storage.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    patterns: Vec<Regex>,
}

impl Redactor {
    /// Create a new `Redactor` with the default secret patterns.
    pub fn new() -> Self {
        Self {
            patterns: vec![
                // Bearer tokens: Bearer <token>
                Regex::new(r"(?i)Bearer\s+[\w\-_.]+").unwrap(),
                // OpenAI-style API keys: sk-...
                Regex::new(r"sk-[A-Za-z0-9]{20,}").unwrap(),
                // GitHub personal access tokens: ghp_...
                Regex::new(r"ghp_[A-Za-z0-9]{36,}").unwrap(),
                // AWS access key IDs: AKIA...
                Regex::new(r"AKIA[0-9A-Z]{16}").unwrap(),
                // Generic "key=..." or "password=..." or "secret=..." values
                Regex::new(r"(?i)(api[_-]?key|secret|password|token)\s*[:=]\s*[\S]+").unwrap(),
                // Database connection strings with embedded credentials
                Regex::new(r"(?i)(postgres|postgresql|mongodb|mysql|redis)://[^:@\s]+:[^:@\s]+@")
                    .unwrap(),
            ],
        }
    }

    /// Redact all matched secrets in `text`, replacing each match with `[REDACTED]`.
    pub fn redact(&self, text: &str) -> String {
        let mut result = text.to_string();
        for pattern in &self.patterns {
            result = pattern.replace_all(&result, "[REDACTED]").to_string();
        }
        result
    }

    /// Redact secrets and truncate to a preview length.
    pub fn preview(&self, text: &str, max_len: usize) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        let redacted = self.redact(text);
        let truncated: String = redacted.chars().take(max_len).collect();
        if truncated.len() < redacted.len() {
            Some(format!("{}…", truncated))
        } else {
            Some(truncated)
        }
    }
}

static REDACTOR: OnceLock<Redactor> = OnceLock::new();

/// Convenience: redact using a shared global redactor instance.
pub fn redact_global(text: &str) -> String {
    REDACTOR.get_or_init(Redactor::new).redact(text)
}

/// Convenience: preview using a shared global redactor instance.
pub fn preview_global(text: &str, max_len: usize) -> Option<String> {
    REDACTOR.get_or_init(Redactor::new).preview(text, max_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_bearer_token() {
        let r = Redactor::new();
        let out = r.redact("Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9");
        assert!(!out.contains("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_sk_key() {
        let r = Redactor::new();
        let out = r.redact("key: sk-abcdef1234567890abcdef1234567890abcdef");
        assert!(!out.contains("sk-abcdef"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_ghp_token() {
        let r = Redactor::new();
        let out = r.redact("token=ghp_abcdefghijklmnopqrstuvwxyz012345678");
        assert!(!out.contains("ghp_"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_aws_key() {
        let r = Redactor::new();
        let out = r.redact("AKIAIOSFODNN7EXAMPLE");
        assert!(!out.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_db_credentials() {
        let r = Redactor::new();
        let out = r.redact("postgres://admin:secretpassword@db.example.com:5432/mydb");
        assert!(!out.contains("secretpassword"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn preview_truncates() {
        let r = Redactor::new();
        let out = r.preview("this is a long payload that should be truncated", 10);
        assert!(out.is_some());
        let u = out.unwrap();
        assert!(u.chars().count() <= 11); // 10 chars + ellipsis
        assert!(u.ends_with('…'));
    }

    #[test]
    fn preview_none_on_empty() {
        let r = Redactor::new();
        assert!(r.preview("", 100).is_none());
    }
}
