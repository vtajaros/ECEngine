use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const REPO: &str = "vtajaros/ECEngine";
pub const COMPANION_REPO: &str = "vtajaros/ECEngine-companion-app";
pub const LATEST_API: &str = "https://api.github.com/repos/vtajaros/ECEngine/releases/latest";
pub const RELEASE_URL_PREFIX: &str = "https://github.com/vtajaros/ECEngine/releases";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub update_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    pub supports_auto_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn supports_auto_update(is_packaged: bool) -> bool {
    if !is_packaged {
        return false;
    }
    if cfg!(target_os = "windows") {
        return true;
    }
    if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() {
        return true;
    }
    false
}

pub fn parse_version(v: &str) -> Option<[u64; 3]> {
    let trimmed = v.trim().strip_prefix('v').unwrap_or(v.trim());
    let base = trimmed.split('-').next()?;
    let mut parts = base.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some([major, minor, patch])
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    a > b
}

pub fn is_allowed_release_url(url: &str) -> bool {
    url.starts_with(RELEASE_URL_PREFIX)
        || url == format!("https://github.com/{REPO}")
        || url == format!("https://github.com/{COMPANION_REPO}")
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: Option<String>,
    html_url: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
}

pub async fn check_for_update(current_version: &str, is_packaged: bool) -> UpdateCheckResult {
    let can_auto = supports_auto_update(is_packaged);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("ECEngine-UpdateChecker")
        .build();
    let Ok(client) = client else {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            supports_auto_update: can_auto,
            error: Some("Failed to build HTTP client".into()),
        };
    };

    let resp = match client
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return UpdateCheckResult {
                current_version: current_version.to_string(),
                update_available: false,
                latest_version: None,
                release_url: None,
                supports_auto_update: can_auto,
                error: Some(e.to_string()),
            };
        }
    };

    if !resp.status().is_success() {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            supports_auto_update: can_auto,
            error: Some(format!("HTTP {}", resp.status().as_u16())),
        };
    }

    let data: GithubRelease = match resp.json().await {
        Ok(d) => d,
        Err(e) => {
            return UpdateCheckResult {
                current_version: current_version.to_string(),
                update_available: false,
                latest_version: None,
                release_url: None,
                supports_auto_update: can_auto,
                error: Some(e.to_string()),
            };
        }
    };

    let Some(tag) = data.tag_name else {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            supports_auto_update: can_auto,
            error: None,
        };
    };
    if data.draft.unwrap_or(false) || data.prerelease.unwrap_or(false) {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            supports_auto_update: can_auto,
            error: None,
        };
    }

    let release_url = match data.html_url {
        Some(u) if u.starts_with(RELEASE_URL_PREFIX) => u,
        _ => format!("{RELEASE_URL_PREFIX}/tag/{tag}"),
    };

    UpdateCheckResult {
        current_version: current_version.to_string(),
        update_available: is_newer_version(&tag, current_version),
        latest_version: Some(tag.strip_prefix('v').unwrap_or(&tag).to_string()),
        release_url: Some(release_url),
        supports_auto_update: can_auto,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v0.2.0", "0.1.1"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("0.1.1", "0.1.1"));
        assert!(!is_newer_version("0.1.0", "0.1.1"));
        assert!(is_allowed_release_url("https://github.com/vtajaros/ECEngine/releases/tag/v0.2.0"));
        assert!(!is_allowed_release_url("https://evil.example/releases"));
    }
}
