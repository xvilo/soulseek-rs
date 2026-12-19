//! The parts of GitHub's release JSON the updater reads, and whether a
//! release is newer than the running build.

use serde::Deserialize;

use semver::Version;

use crate::build::{BuildInfo, Channel};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub target_commitish: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

impl Release {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// The version as it appears in asset names: the tag without its `v`.
    #[must_use]
    pub fn label(&self) -> &str {
        self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name)
    }

    #[must_use]
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }

    #[must_use]
    pub fn is_newer_than(&self, build: &BuildInfo) -> bool {
        match build.channel {
            Channel::Stable => {
                let (Some(release), Ok(running)) = (
                    self.tag_name
                        .strip_prefix('v')
                        .and_then(|v| Version::parse(v).ok()),
                    Version::parse(&build.version),
                ) else {
                    return false;
                };
                release > running
            }
            // Main only moves forward and the workflow cancels older runs,
            // so a different commit on the tag is a newer build.
            Channel::Latest => {
                self.tag_name == "latest"
                    && !self.target_commitish.is_empty()
                    && self.target_commitish != build.commit
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(channel: &str, version: &str, commit: &str) -> BuildInfo {
        BuildInfo::from_values(
            Some(channel),
            Some(version),
            Some(commit),
            Some("o/r"),
            None,
        )
        .unwrap()
    }

    fn release(tag: &str, commit: &str) -> Release {
        Release {
            tag_name: tag.into(),
            target_commitish: commit.into(),
            assets: Vec::new(),
        }
    }

    #[test]
    fn a_stable_build_updates_only_to_a_higher_version() {
        let running = build("stable", "0.2.0", "aaa");
        assert!(release("v0.2.1", "bbb").is_newer_than(&running));
        assert!(release("v0.10.0", "bbb").is_newer_than(&running));
        assert!(!release("v0.2.0", "bbb").is_newer_than(&running));
        assert!(!release("v0.1.9", "bbb").is_newer_than(&running));
    }

    #[test]
    fn a_stable_build_ignores_tags_that_are_not_versions() {
        assert!(!release("latest", "bbb").is_newer_than(&build("stable", "0.2.0", "aaa")));
        assert!(!release("v1.0.0", "bbb").is_newer_than(&build("stable", "dev", "aaa")));
    }

    #[test]
    fn a_latest_build_updates_when_the_latest_tag_moved_to_another_commit() {
        let running = build("latest", "latest", "aaa");
        assert!(release("latest", "bbb").is_newer_than(&running));
        assert!(!release("latest", "aaa").is_newer_than(&running));
        assert!(!release("latest", "").is_newer_than(&running));
    }

    #[test]
    fn a_latest_build_never_jumps_to_a_stable_release() {
        assert!(!release("v9.0.0", "bbb").is_newer_than(&build("latest", "latest", "aaa")));
    }

    #[test]
    fn the_label_drops_the_tags_v() {
        assert_eq!(release("v0.3.0", "").label(), "0.3.0");
        assert_eq!(release("latest", "").label(), "latest");
    }

    #[test]
    fn github_json_parses_and_extra_fields_are_ignored() {
        let json = r#"{"tag_name":"v0.3.0","target_commitish":"main","draft":false,
            "assets":[{"name":"SHA256SUMS","browser_download_url":"https://x/SHA256SUMS","size":1}]}"#;
        let release = Release::parse(json).unwrap();
        assert_eq!(release.tag_name, "v0.3.0");
        assert_eq!(
            release.asset("SHA256SUMS").unwrap().browser_download_url,
            "https://x/SHA256SUMS"
        );
        assert!(Release::parse("{\"message\":\"Not Found\"}").is_err());
    }
}
