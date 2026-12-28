use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const GITHUB_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/Quentinbest/grammatical-analysis/releases/latest";
pub const GITHUB_RELEASES_PAGE_URL: &str =
    "https://github.com/Quentinbest/grammatical-analysis/releases";
pub const BREW_UPGRADE_COMMAND: &str =
    "brew upgrade --cask --no-quarantine grammatical-analysis";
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

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn sanitize_release_url(candidate: Option<&str>) -> String {
    match candidate.map(str::trim) {
        Some(url)
            if url.starts_with("https://github.com/Quentinbest/grammatical-analysis/") =>
        {
            url.to_string()
        }
        _ => GITHUB_RELEASES_PAGE_URL.to_string(),
    }
}

pub fn parse_github_release_payload(
    current_version: &str,
    body: &str,
) -> Result<ReleaseCheckResult, String> {
    let payload: GithubLatestReleasePayload =
        serde_json::from_str(body).map_err(|e| format!("invalid GitHub release response: {e}"))?;
    let latest_version = payload
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    if parse_semver(&latest_version).is_none() {
        return Err(format!("unrecognized release tag: {}", payload.tag_name));
    }
    let has_update =
        !payload.draft && !payload.prerelease && is_newer_version(current_version, &latest_version);
    Ok(ReleaseCheckResult {
        current_version: current_version.trim().trim_start_matches(['v', 'V']).to_string(),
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
        assert!(!is_newer_version("0.11.0", "v0.11.0"));
        assert!(!is_newer_version("0.11.0", "0.10.9"));
        assert!(!is_newer_version("0.11.0", "invalid"));
    }

    #[test]
    fn parses_valid_release_payload_and_sanitizes_untrusted_url() {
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
    }

    #[test]
    fn ignores_prerelease_and_draft_updates() {
        let prerelease = r#"{
            "tag_name": "v0.12.0-rc.1",
            "html_url": "https://github.com/Quentinbest/grammatical-analysis/releases/tag/v0.12.0-rc.1",
            "draft": false,
            "prerelease": true
        }"#;
        let result = parse_github_release_payload("0.11.0", prerelease).expect("parse prerelease");
        assert!(!result.has_update);
    }
}
