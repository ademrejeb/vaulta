//! TOML configuration with validation and documented environment overrides.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::errors::{Result, VaultaError};
use crate::models::Shell;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: GeneralSettings,
    pub database: DatabaseSettings,
    pub search: SearchSettings,
    pub capture: CaptureSettings,
    pub security: SecuritySettings,
    pub ui: UiSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GeneralSettings {
    pub default_shell: String,
    pub default_view: String,
    pub confirm_execution: bool,
    pub show_suggestions: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseSettings {
    pub backup_on_upgrade: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchSettings {
    pub fuzzy_enabled: bool,
    pub intent_enabled: bool,
    pub semantic_enabled: bool,
    pub max_results: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureSettings {
    pub enabled: bool,
    pub exclude_directories: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub redact_secrets: bool,
    pub min_length: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecuritySettings {
    pub require_confirmation_for_elevated: bool,
    pub require_confirmation_for_destructive: bool,
    pub allow_shell_execution: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiSettings {
    pub theme: String,
    pub show_usage_statistics: bool,
    pub page_size: usize,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            default_shell: Shell::default_for_platform().as_str().to_string(),
            default_view: "dashboard".to_string(),
            confirm_execution: true,
            show_suggestions: true,
        }
    }
}

impl Default for DatabaseSettings {
    fn default() -> Self {
        Self {
            backup_on_upgrade: true,
        }
    }
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            fuzzy_enabled: true,
            intent_enabled: true,
            semantic_enabled: false,
            max_results: 20,
        }
    }
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            exclude_directories: Vec::new(),
            exclude_patterns: Vec::new(),
            redact_secrets: true,
            min_length: 3,
        }
    }
}

impl Default for SecuritySettings {
    fn default() -> Self {
        Self {
            require_confirmation_for_elevated: true,
            require_confirmation_for_destructive: true,
            allow_shell_execution: true,
        }
    }
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "auto".to_string(),
            show_usage_statistics: true,
            page_size: 50,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let mut config = if path.exists() {
            let text = std::fs::read_to_string(path).map_err(|error| {
                VaultaError::Config(format!("cannot read {}: {error}", path.display()))
            })?;
            toml::from_str::<Config>(&text).map_err(|error| {
                VaultaError::Config(format!(
                    "invalid configuration in {}: {error}",
                    path.display()
                ))
            })?
        } else {
            Config::default()
        };
        config.apply_env_overrides()?;
        config.validate()?;
        Ok(config)
    }

    pub fn apply_env_overrides(&mut self) -> Result<()> {
        if let Ok(value) = std::env::var("VAULTA_DEFAULT_SHELL") {
            self.general.default_shell = value;
        }
        if let Ok(value) = std::env::var("VAULTA_MAX_RESULTS") {
            self.search.max_results = value
                .parse()
                .map_err(|_| VaultaError::Config("VAULTA_MAX_RESULTS must be a number".into()))?;
        }
        if let Ok(value) = std::env::var("VAULTA_THEME") {
            self.ui.theme = value;
        }
        if let Ok(value) = std::env::var("VAULTA_FUZZY") {
            self.search.fuzzy_enabled = parse_bool("VAULTA_FUZZY", &value)?;
        }
        if let Ok(value) = std::env::var("VAULTA_CAPTURE") {
            self.capture.enabled = parse_bool("VAULTA_CAPTURE", &value)?;
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        let mut problems = Vec::new();
        if self.general.default_shell.parse::<Shell>().is_err() {
            problems.push(format!(
                "general.default_shell `{}` is not a known shell",
                self.general.default_shell
            ));
        }
        if !matches!(
            self.general.default_view.as_str(),
            "dashboard" | "commands" | "search"
        ) {
            problems.push("general.default_view must be dashboard, commands or search".to_string());
        }
        if !(1..=500).contains(&self.search.max_results) {
            problems.push("search.max_results must be between 1 and 500".to_string());
        }
        if !matches!(self.ui.theme.as_str(), "auto" | "dark" | "light") {
            problems.push("ui.theme must be auto, dark or light".to_string());
        }
        if !(1..=500).contains(&self.ui.page_size) {
            problems.push("ui.page_size must be between 1 and 500".to_string());
        }
        if self.capture.min_length > 200 {
            problems.push("capture.min_length must be at most 200".to_string());
        }
        for pattern in &self.capture.exclude_patterns {
            if pattern.trim().is_empty() {
                problems.push("capture.exclude_patterns contains an empty pattern".to_string());
            }
        }
        for directory in &self.capture.exclude_directories {
            if directory.trim().is_empty() {
                problems
                    .push("capture.exclude_directories contains an empty directory".to_string());
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(VaultaError::Config(problems.join("; ")))
        }
    }

    pub fn default_shell(&self) -> Shell {
        self.general
            .default_shell
            .parse()
            .unwrap_or_else(|_| Shell::default_for_platform())
    }

    /// Serialize with comments for `vaulta config init`.
    pub fn to_documented_toml(&self) -> Result<String> {
        let mut body =
            toml::to_string_pretty(self).map_err(|error| VaultaError::Config(error.to_string()))?;
        body.insert_str(
            0,
            "# Vaulta configuration. Values below are the supported defaults.\n\
             # Environment overrides: VAULTA_DEFAULT_SHELL, VAULTA_MAX_RESULTS,\n\
             # VAULTA_THEME, VAULTA_FUZZY, VAULTA_CAPTURE.\n\n",
        );
        Ok(body)
    }
}

fn parse_bool(name: &str, value: &str) -> Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(VaultaError::Config(format!(
            "{name} must be true/false or 1/0"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(Config::default().validate().is_ok());
    }

    #[test]
    fn invalid_theme_is_rejected() {
        let mut config = Config::default();
        config.ui.theme = "neon".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn unknown_keys_fail_loudly() {
        let error = toml::from_str::<Config>("[general]\nnot_a_key = 1\n").unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn round_trips_through_toml() {
        let text = Config::default().to_documented_toml().unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.search.max_results, 20);
        assert_eq!(parsed.ui.theme, "auto");
    }
}
