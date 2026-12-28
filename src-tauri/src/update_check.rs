use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const GITHUB_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/Quentinbest/grammatical-analysis/releases/latest";
pub const GITHUB_RELEASES_PAGE_URL: &str =
    "https://github.com/Quentinbest/grammatical-analysis/releases";
pub const BREW_UPGRADE_COMMAND: &str = "brew upgrade --cask grammatical-analysis";
pub const QUARANTINE_FIX_COMMAND: &str =
    "xattr -dr com.apple.quarantine \"/Applications/Grammatical Analysis.app\"";

const RELEASE_CHECK_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub published_at: Option<String>,
    pub brew_upgrade_command: String,
    pub quarantine_fix_command: String,
}

#[derive(Debug, Deserialize)]
struct GithubLatestReleasePayload {
    tag_name: String,
    html_url: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn strip_single_v_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    parse_semver_parts(raw).map(|(major, minor, patch, _)| (major, minor, patch))
}

fn parse_semver_parts(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let without_v = strip_single_v_prefix(raw);
    let without_build = without_v.split('+').next()?;
    let (core, is_prerelease) = match without_build.split_once('-') {
        Some((c, pre)) => {
            if pre.trim().is_empty() {
                return None;
            }
            (c, true)
        }
        None => (without_build, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, is_prerelease))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_parts(current), parse_semver_parts(latest)) {
        (Some((c_maj, c_min, c_pat, c_pre)), Some((l_maj, l_min, l_pat, l_pre))) => {
            (l_maj, l_min, l_pat, !l_pre) > (c_maj, c_min, c_pat, !c_pre)
        }
        _ => false,
    }
}

fn sanitize_release_url(candidate: Option<&str>) -> String {
    let Some(raw) = candidate.map(str::trim).filter(|s| !s.is_empty()) else {
        return GITHUB_RELEASES_PAGE_URL.to_string();
    };
    if raw.contains("..") || raw.contains('\\') {
        return GITHUB_RELEASES_PAGE_URL.to_string();
    }
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return GITHUB_RELEASES_PAGE_URL.to_string();
    };
    if parsed.scheme() == "https"
        && parsed.host_str() == Some("github.com")
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.path().starts_with("/Quentinbest/grammatical-analysis/")
    {
        parsed.to_string()
    } else {
        GITHUB_RELEASES_PAGE_URL.to_string()
    }
}

pub fn parse_github_release_payload(
    current_version: &str,
    body: &str,
) -> Result<ReleaseCheckResult, String> {
    let payload: GithubLatestReleasePayload =
        serde_json::from_str(body).map_err(|e| format!("invalid GitHub release response: {e}"))?;
    let latest_version = strip_single_v_prefix(&payload.tag_name).to_string();
    let Some((_, _, _, latest_is_prerelease)) = parse_semver_parts(&latest_version) else {
        return Err(format!("unrecognized release tag: {}", payload.tag_name));
    };
    let has_update = !payload.draft
        && !payload.prerelease
        && !latest_is_prerelease
        && is_newer_version(current_version, &latest_version);
    Ok(ReleaseCheckResult {
        current_version: strip_single_v_prefix(current_version).to_string(),
        latest_version,
        has_update,
        release_url: sanitize_release_url(payload.html_url.as_deref()),
        published_at: payload
            .published_at
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        brew_upgrade_command: BREW_UPGRADE_COMMAND.to_string(),
        quarantine_fix_command: QUARANTINE_FIX_COMMAND.to_string(),
    })
}

pub async fn fetch_latest_release(current_version: &str) -> Result<ReleaseCheckResult, String> {
    let client = reqwest::Client::builder()
        .timeout(RELEASE_CHECK_TIMEOUT)
        .user_agent(format!("grammatical-analysis/{current_version}"))
        .build()
        .map_err(|e| format!("failed to create HTTP client: {e}"))?;

    let response = client
        .get(GITHUB_LATEST_RELEASE_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("failed to reach GitHub Releases: {e}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|e| format!("failed to read release payload: {e}"))?;
    parse_github_release_payload(current_version, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("0.11.0", "v0.11.1"));
        assert!(is_newer_version("0.11.0", "0.12.0"));
        assert!(is_newer_version("0.11.0", "1.0.0"));
        assert!(is_newer_version("0.12.0-rc.1", "0.12.0"));
        assert!(!is_newer_version("0.12.0", "0.12.0-rc.1"));
        assert!(!is_newer_version("0.11.0", "v0.11.0"));
        assert!(!is_newer_version("0.11.0", "0.10.9"));
        assert!(!is_newer_version("0.11.0", "invalid"));
        assert_eq!(parse_semver("vvv0.12.0"), None);
    }

    #[test]
    fn parses_valid_release_payload_and_sanitizes_untrusted_or_traversal_urls() {
        let body = r#"{
            "tag_name": "v0.12.0",
            "html_url": "https://evil.example/download",
            "published_at": "2026-12-28T12:00:00Z",
            "draft": false,
            "prerelease": false
        }"#;
        let result = parse_github_release_payload("0.11.0", body).expect("parse release");
        assert!(result.has_update);
        assert_eq!(result.current_version, "0.11.0");
        assert_eq!(result.latest_version, "0.12.0");
        assert_eq!(result.release_url, GITHUB_RELEASES_PAGE_URL);
        assert_eq!(result.brew_upgrade_command, BREW_UPGRADE_COMMAND);
        assert!(!result.brew_upgrade_command.contains("--no-quarantine"));

        let traversal = r#"{
            "tag_name": "v0.12.0",
            "html_url": "https://github.com/Quentinbest/grammatical-analysis/../../attacker/evil/releases/tag/v0.12.0",
            "draft": false,
            "prerelease": false
        }"#;
        let sanitized = parse_github_release_payload("0.11.0", traversal).expect("parse traversal");
        assert_eq!(sanitized.release_url, GITHUB_RELEASES_PAGE_URL);
    }

    #[test]
    fn ignores_prerelease_tags_and_draft_updates() {
        let prerelease = r#"{
            "tag_name": "v0.12.0-rc.1",
            "html_url": "https://github.com/Quentinbest/grammatical-analysis/releases/tag/v0.12.0-rc.1",
            "draft": false,
            "prerelease": false
        }"#;
        let result = parse_github_release_payload("0.11.0", prerelease).expect("parse prerelease");
        assert!(!result.has_update);
    }
}
