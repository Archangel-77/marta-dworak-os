//! Deterministic, whitelisted OS actions understood without the model.
//!
//! This is a small language-to-OS surface: status queries, guarded local
//! backup/health operations, opening known desktop apps, and playing http(s)
//! URLs in Haruna. It is not a shell and never accepts arbitrary commands.

/// Whitelisted safe actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    FirewallStatus,
    NetworkStatus,
    BackupStatus,
    BackupRun,
    HealthStatus,
    OpenApp(&'static str),
    PlayUrl(String),
}

const APPS: &[(&str, &str)] = &[
    ("chrome", "/usr/bin/google-chrome"),
    ("google chrome", "/usr/bin/google-chrome"),
    ("browser", "/usr/bin/google-chrome"),
    ("thunderbird", "/usr/bin/thunderbird"),
    ("email", "/usr/bin/thunderbird"),
    ("mail", "/usr/bin/thunderbird"),
    ("haruna", "/usr/bin/haruna"),
    ("video", "/usr/bin/haruna"),
    ("video player", "/usr/bin/haruna"),
    ("libreoffice", "/usr/bin/libreoffice"),
    ("office", "/usr/bin/libreoffice"),
    ("dolphin", "/usr/bin/dolphin"),
    ("files", "/usr/bin/dolphin"),
    ("file manager", "/usr/bin/dolphin"),
    ("konsole", "/usr/bin/konsole"),
    ("terminal", "/usr/bin/konsole"),
    ("kate", "/usr/bin/kate"),
    ("editor", "/usr/bin/kate"),
    ("okular", "/usr/bin/okular"),
    ("pdf", "/usr/bin/okular"),
    ("gwenview", "/usr/bin/gwenview"),
    ("images", "/usr/bin/gwenview"),
    ("spectacle", "/usr/bin/spectacle"),
    ("screenshot", "/usr/bin/spectacle"),
    ("ark", "/usr/bin/ark"),
    ("archive", "/usr/bin/ark"),
    ("kcalc", "/usr/bin/kcalc"),
    ("calculator", "/usr/bin/kcalc"),
    ("keepassxc", "/usr/bin/keepassxc"),
    ("passwords", "/usr/bin/keepassxc"),
    ("password manager", "/usr/bin/keepassxc"),
    ("help", "/usr/local/bin/marta-help"),
    ("marta help", "/usr/local/bin/marta-help"),
];

/// Only http/https URLs without whitespace/control characters are accepted.
pub fn is_safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && url.len() > 8
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\'')
}

/// Parse a deterministic, whitelisted OS action. Unknown utterances return
/// `None` and fall through to the normal model resolver.
pub fn parse(input: &str) -> Option<Action> {
    let original = input.trim().trim_end_matches(['.', '!', '?']).trim();
    if original.is_empty() {
        return None;
    }
    let lower = original.to_ascii_lowercase();
    match lower.as_str() {
        "firewall status" | "show firewall status" | "firewall" => {
            return Some(Action::FirewallStatus)
        }
        "network status"
        | "show network status"
        | "wifi status"
        | "show wifi status"
        | "network" => return Some(Action::NetworkStatus),
        "backup status" | "show backup status" | "backups" => return Some(Action::BackupStatus),
        "backup now" | "run backup" | "start backup" => return Some(Action::BackupRun),
        "health status" | "show health" | "marta health" | "system health" | "health" => {
            return Some(Action::HealthStatus)
        }
        "marta help" | "open help" | "launch help" => {
            return Some(Action::OpenApp("/usr/local/bin/marta-help"))
        }
        _ => {}
    }

    for prefix in ["play ", "watch ", "open url ", "open link "] {
        if lower.starts_with(prefix) {
            let url = original[prefix.len()..].trim();
            if is_safe_url(url) {
                return Some(Action::PlayUrl(url.to_string()));
            }
        }
    }

    for prefix in ["open ", "launch ", "start ", "run "] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let app = rest.trim();
            if let Some((_, bin)) = APPS.iter().find(|(name, _)| *name == app) {
                return Some(Action::OpenApp(bin));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_and_backup_actions() {
        assert_eq!(parse("firewall status"), Some(Action::FirewallStatus));
        assert_eq!(parse("show network status"), Some(Action::NetworkStatus));
        assert_eq!(parse("backup status"), Some(Action::BackupStatus));
        assert_eq!(parse("backup now"), Some(Action::BackupRun));
        assert_eq!(parse("marta health"), Some(Action::HealthStatus));
    }

    #[test]
    fn parses_whitelisted_apps_only() {
        assert_eq!(
            parse("open google chrome"),
            Some(Action::OpenApp("/usr/bin/google-chrome"))
        );
        assert_eq!(
            parse("open terminal"),
            Some(Action::OpenApp("/usr/bin/konsole"))
        );
        assert_eq!(
            parse("launch email"),
            Some(Action::OpenApp("/usr/bin/thunderbird"))
        );
        assert_eq!(parse("open unknown-app"), None);
        assert_eq!(parse("run rm -rf /"), None);
    }

    #[test]
    fn parses_only_safe_http_urls() {
        assert_eq!(
            parse("play https://www.youtube.com/watch?v=abc123"),
            Some(Action::PlayUrl(
                "https://www.youtube.com/watch?v=abc123".into()
            ))
        );
        assert_eq!(parse("play file:///etc/passwd"), None);
        assert_eq!(parse("play javascript:alert(1)"), None);
        assert_eq!(parse("play https://example.com/a b"), None);
        assert_eq!(
            parse("play http://example.com"),
            Some(Action::PlayUrl("http://example.com".into()))
        );
        assert_eq!(
            parse("watch HTTPS://EXAMPLE.COM/path?q=1"),
            Some(Action::PlayUrl("HTTPS://EXAMPLE.COM/path?q=1".into()))
        );
        assert_eq!(
            parse("open link https://example.com/x"),
            Some(Action::PlayUrl("https://example.com/x".into()))
        );
        assert_eq!(parse("play https://"), None);
        assert_eq!(parse("play ftp://example.com/file"), None);
        assert_eq!(parse("play data:text/plain,hi"), None);
        assert_eq!(parse("play https://example.com/\"quote\""), None);
        assert_eq!(parse("play https://example.com/'quote'"), None);
        assert_eq!(parse("play https://example.com/\nnext"), None);
        assert!(!is_safe_url("https://example.com/\"quote\""));
        assert!(!is_safe_url("https://example.com/a b"));
    }

    #[test]
    fn whitelists_apps_and_rejects_shell_injection() {
        for (name, bin) in APPS {
            let phrase = format!("open {name}");
            assert_eq!(
                parse(&phrase),
                Some(Action::OpenApp(bin)),
                "phrase: {phrase}"
            );
        }
        assert_eq!(
            parse("open calculator!"),
            Some(Action::OpenApp("/usr/bin/kcalc"))
        );
        assert_eq!(parse("launch chrome; rm -rf /"), None);
        assert_eq!(parse("run terminal && whoami"), None);
        assert_eq!(parse("open chrome --disable-web-security"), None);
        assert_eq!(parse("start /bin/sh"), None);
        assert_eq!(parse("firewall status?"), Some(Action::FirewallStatus));
    }
}
