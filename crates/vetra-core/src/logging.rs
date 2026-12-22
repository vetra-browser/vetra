pub const DEFAULT_LOG_FILTER: &str = "vetra=info,warn";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLogFilter {
    pub directive: String,
    pub invalid_vetra_log: Option<String>,
}

pub fn resolve_log_filter(vetra_log: Option<&str>, rust_log: Option<&str>) -> ResolvedLogFilter {
    let fallback_directive = || {
        rust_log
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_LOG_FILTER)
            .to_string()
    };

    let Some(raw) = vetra_log.map(str::trim).filter(|s| !s.is_empty()) else {
        return ResolvedLogFilter {
            directive: fallback_directive(),
            invalid_vetra_log: None,
        };
    };

    let directive = match raw.to_ascii_lowercase().as_str() {
        "trace" => "vetra=trace,warn",
        "debug" => "vetra=debug,warn",
        "info" => "vetra=info,warn",
        "warn" | "warning" => "warn",
        "error" => "error",
        "off" | "none" => "off",
        _ => {
            return ResolvedLogFilter {
                directive: fallback_directive(),
                invalid_vetra_log: Some(raw.to_string()),
            };
        }
    };

    ResolvedLogFilter {
        directive: directive.to_string(),
        invalid_vetra_log: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_vetra_log_env_levels_with_rust_log_fallback() {
        assert_eq!(
            resolve_log_filter(Some("debug"), Some("trace")),
            ResolvedLogFilter {
                directive: "vetra=debug,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("  TRACE "), None),
            ResolvedLogFilter {
                directive: "vetra=trace,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("Info"), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("warn"), None),
            ResolvedLogFilter {
                directive: "warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("error"), None),
            ResolvedLogFilter {
                directive: "error".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("off"), None),
            ResolvedLogFilter {
                directive: "off".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(None, Some("vetra_ui=trace,warn")),
            ResolvedLogFilter {
                directive: "vetra_ui=trace,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("   "), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: None,
            }
        );
        assert_eq!(
            resolve_log_filter(Some("bogus"), None),
            ResolvedLogFilter {
                directive: "vetra=info,warn".into(),
                invalid_vetra_log: Some("bogus".into()),
            }
        );
    }
}
