//! Best-effort secret detection and redaction.
//!
//! Rules cover the shapes developers leak most often: cloud keys, GitHub and
//! Slack tokens, JWTs, Authorization headers, password/key assignments,
//! connection-string credentials and private key blocks. A high-entropy
//! heuristic catches the long tail. False positives are possible and are
//! reported; Vaulta never claims perfect detection.

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::SecurityError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionMatch {
    pub kind: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionReport {
    pub text: String,
    pub matches: Vec<RedactionMatch>,
}

impl RedactionReport {
    pub fn had_secrets(&self) -> bool {
        !self.matches.is_empty()
    }

    pub fn kinds(&self) -> Vec<&str> {
        self.matches.iter().map(|item| item.kind.as_str()).collect()
    }
}

type Rule = (String, Box<dyn Fn(&str) -> (String, usize)>);

const PLACEHOLDER: &str = "<redacted>";

/// Compiled redaction rule set. Construction compiles every regex once.
pub struct Redactor {
    rules: Vec<Rule>,
}

impl Default for Redactor {
    fn default() -> Self {
        Self::new()
    }
}

impl Redactor {
    pub fn new() -> Self {
        Self {
            rules: builtin_rules(),
        }
    }

    /// Add user-supplied regex patterns (from `capture.exclude_patterns`-like
    /// config, but for redaction). Invalid regexes are a hard error.
    pub fn with_custom_patterns(patterns: &[String]) -> Result<Self, SecurityError> {
        let mut rules = builtin_rules();
        for pattern in patterns {
            let regex = Regex::new(pattern).map_err(|error| {
                SecurityError::Redaction(format!("invalid redaction pattern `{pattern}`: {error}"))
            })?;
            rules.push((
                "custom".to_string(),
                Box::new(move |text: &str| replace_all(text, &regex, PLACEHOLDER)),
            ));
        }
        Ok(Self { rules })
    }

    pub fn redact(&self, text: &str) -> Result<RedactionReport, SecurityError> {
        let mut current = text.to_string();
        let mut matches = Vec::new();
        for (kind, rule) in &self.rules {
            let (next, count) = rule(&current);
            if count > 0 {
                matches.push(RedactionMatch {
                    kind: kind.clone(),
                    count,
                });
                current = next;
            }
        }
        Ok(RedactionReport {
            text: current,
            matches,
        })
    }

    /// True when the text contains something the rule set considers secret.
    pub fn contains_secret(&self, text: &str) -> bool {
        self.redact(text)
            .map(|report| report.had_secrets())
            .unwrap_or(false)
    }
}

fn replace_all(text: &str, regex: &Regex, placeholder: &str) -> (String, usize) {
    let count = regex.find_iter(text).count();
    if count == 0 {
        return (text.to_string(), 0);
    }
    (regex.replace_all(text, placeholder).into_owned(), count)
}

fn builtin_rules() -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();

    rules.push((
        "private-key".to_string(),
        Box::new(|text: &str| {
            let regex = Regex::new(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            )
            .expect("static regex");
            replace_all(text, &regex, "<redacted:private-key>")
        }),
    ));

    // Connection-string credentials: keep scheme and user, mask the password.
    rules.push((
        "connection-url".to_string(),
        Box::new(|text: &str| {
            let regex = Regex::new(
                r"(?i)\b(postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|redis|amqp|amqps)://([^:\s/@]+):([^@\s/]+)@",
            )
            .expect("static regex");
            let mut count = 0;
            let replaced = regex.replace_all(text, |caps: &regex::Captures<'_>| {
                count += 1;
                format!("{}://{}:<redacted>@", &caps[1], &caps[2])
            });
            (replaced.into_owned(), count)
        }),
    ));

    // Authorization headers.
    rules.push((
        "authorization-header".to_string(),
        Box::new(|text: &str| {
            let regex = Regex::new(
                r"(?i)\b(authorization\s*:\s*)(bearer|basic|token)\s+[A-Za-z0-9\-._~+/]+=*",
            )
            .expect("static regex");
            let mut count = 0;
            let replaced = regex.replace_all(text, |caps: &regex::Captures<'_>| {
                count += 1;
                format!("{}{} <redacted>", &caps[1], &caps[2])
            });
            (replaced.into_owned(), count)
        }),
    ));

    // KEY=value / key: value assignments for secret-looking names.
    rules.push((
        "secret-assignment".to_string(),
        Box::new(|text: &str| {
            let regex = Regex::new(
                r#"(?i)\b([A-Z0-9_]*(?:PASSWORD|PASSWD|PWD|SECRET|TOKEN|API[_-]?KEY|ACCESS[_-]?KEY|PRIVATE[_-]?KEY|CLIENT[_-]?SECRET)[A-Z0-9_]*)(\s*[=:]\s*)("[^"]*"|'[^']*'|[^\s&;|]+)"#,
            )
            .expect("static regex");
            let mut count = 0;
            let replaced = regex.replace_all(text, |caps: &regex::Captures<'_>| {
                count += 1;
                format!("{}{}{}", &caps[1], &caps[2], PLACEHOLDER)
            });
            (replaced.into_owned(), count)
        }),
    ));

    // Flags whose next argument is a credential.
    rules.push((
        "secret-flag".to_string(),
        Box::new(|text: &str| {
            let regex = Regex::new(
                r#"(?i)(--?(?:password|passwd|token|api-key|apikey|secret|client-secret)(?:=|\s+))("[^"]*"|'[^']*'|[^\s&;|]+)"#,
            )
            .expect("static regex");
            let mut count = 0;
            let replaced = regex.replace_all(text, |caps: &regex::Captures<'_>| {
                count += 1;
                format!("{}{}", &caps[1], PLACEHOLDER)
            });
            (replaced.into_owned(), count)
        }),
    ));

    let token_rules: &[(&str, &str)] = &[
        ("aws-access-key", r"\bAKIA[0-9A-Z]{16}\b"),
        (
            "aws-secret-key",
            r"(?i)\baws_secret_access_key\s*[=:]\s*[A-Za-z0-9/+=]{40}\b",
        ),
        ("github-token", r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
        ("github-pat", r"\bgithub_pat_[A-Za-z0-9_]{22,}\b"),
        ("slack-token", r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b"),
        ("stripe-key", r"\b[rs]k_live_[0-9A-Za-z]{16,}\b"),
        ("google-api-key", r"\bAIza[0-9A-Za-z\-_]{35}\b"),
        (
            "jwt",
            r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b",
        ),
        ("bearer-token", r"(?i)\bbearer\s+[A-Za-z0-9\-._~+/]{16,}=*"),
        ("npm-token", r"\bnpm_[A-Za-z0-9]{36}\b"),
        ("openai-key", r"\bsk-[A-Za-z0-9]{20,}\b"),
    ];
    for (kind, pattern) in token_rules {
        let kind = kind.to_string();
        let placeholder = format!("<redacted:{kind}>");
        let regex = Regex::new(pattern).expect("static regex");
        rules.push((
            kind,
            Box::new(move |text: &str| replace_all(text, &regex, &placeholder)),
        ));
    }

    // Last resort: long, mixed-class, base64-ish tokens with high entropy.
    rules.push((
        "high-entropy".to_string(),
        Box::new(|text: &str| redact_high_entropy(text)),
    ));

    rules
}

fn redact_high_entropy(text: &str) -> (String, usize) {
    let mut output = String::with_capacity(text.len());
    let mut count = 0;
    let mut token = String::new();

    let flush = |token: &mut String, output: &mut String, count: &mut usize| {
        if is_high_entropy_secret(token) {
            output.push_str("<redacted:high-entropy>");
            *count += 1;
        } else {
            output.push_str(token);
        }
        token.clear();
    };

    for ch in text.chars() {
        let is_token_char = ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-');
        if is_token_char {
            token.push(ch);
        } else {
            flush(&mut token, &mut output, &mut count);
            output.push(ch);
        }
    }
    flush(&mut token, &mut output, &mut count);
    (output, count)
}

fn is_high_entropy_secret(token: &str) -> bool {
    if token.len() < 40 || token.len() > 4096 {
        return false;
    }
    if token.starts_with("http") || token.starts_with("https") {
        return false;
    }
    // Git SHAs and plain hex digests are not secrets.
    if token.len() >= 40 && token.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return false;
    }
    let has_lower = token.chars().any(|ch| ch.is_ascii_lowercase());
    let has_upper = token.chars().any(|ch| ch.is_ascii_uppercase());
    let has_digit = token.chars().any(|ch| ch.is_ascii_digit());
    if !(has_lower && has_upper && has_digit) {
        return false;
    }
    entropy(token) >= 3.6
}

fn entropy(value: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    for ch in value.chars() {
        *counts.entry(ch).or_insert(0usize) += 1;
    }
    let len = value.chars().count() as f64;
    counts
        .values()
        .map(|count| {
            let probability = *count as f64 / len;
            -probability * probability.log2()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(text: &str) -> String {
        Redactor::new().redact(text).unwrap().text
    }

    #[test]
    fn password_assignments_are_redacted() {
        let output = redact("DB_PASSWORD=hunter2 psql -U app");
        assert!(!output.contains("hunter2"));
        assert!(output.contains("DB_PASSWORD="));
    }

    #[test]
    fn connection_urls_keep_the_user_but_not_the_password() {
        let output = redact("psql postgres://app:s3cr3t@db.local:5432/app");
        assert!(!output.contains("s3cr3t"));
        assert!(output.contains("postgres://app:<redacted>@db.local"));
    }

    #[test]
    fn github_tokens_are_redacted() {
        let output = redact("export GH_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789");
        assert!(!output.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
    }

    #[test]
    fn private_key_blocks_are_redacted() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----";
        let report = Redactor::new().redact(key).unwrap();
        assert!(!report.text.contains("abc"));
        assert!(report.kinds().contains(&"private-key"));
    }

    #[test]
    fn authorization_headers_are_redacted() {
        let output = redact("curl -H 'Authorization: Bearer abcdefghijklmnopqrstuvwx' https://api");
        assert!(!output.contains("abcdefghijklmnopqrstuvwx"));
    }

    #[test]
    fn git_shas_are_not_treated_as_secrets() {
        let output = redact("git show 3f4e5d6c7b8a90abcdef1234567890abcdef1234");
        assert_eq!(output, "git show 3f4e5d6c7b8a90abcdef1234567890abcdef1234");
    }

    #[test]
    fn ordinary_commands_pass_through() {
        let text = "docker compose up -d --build";
        assert_eq!(redact(text), text);
    }

    #[test]
    fn custom_patterns_are_supported() {
        let redactor = Redactor::with_custom_patterns(&["internal-[0-9]{4}".to_string()]).unwrap();
        let report = redactor.redact("deploy internal-1234").unwrap();
        assert!(!report.text.contains("internal-1234"));
    }

    #[test]
    fn invalid_custom_patterns_are_errors() {
        assert!(Redactor::with_custom_patterns(&["(unclosed".to_string()]).is_err());
    }
}
