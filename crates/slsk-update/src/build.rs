//! What the release workflow baked into this binary.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Built from a `v*` tag; follows GitHub's latest full release.
    Stable,
    /// Built from main; follows the `latest` prerelease.
    Latest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfo {
    pub channel: Channel,
    pub version: String,
    pub commit: String,
    /// `owner/name`, from the workflow's `github.repository`.
    pub repo: String,
    pub api_base: String,
}

impl BuildInfo {
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Self::from_values(
            option_env!("SEEK_CHANNEL"),
            option_env!("SEEK_VERSION"),
            option_env!("SEEK_COMMIT"),
            option_env!("SEEK_UPDATE_REPO"),
            option_env!("SEEK_UPDATE_API"),
        )
    }

    #[must_use]
    pub fn from_values(
        channel: Option<&str>,
        version: Option<&str>,
        commit: Option<&str>,
        repo: Option<&str>,
        api_base: Option<&str>,
    ) -> Option<Self> {
        let channel = match channel? {
            "stable" => Channel::Stable,
            "latest" => Channel::Latest,
            _ => return None,
        };
        let repo = repo.filter(|repo| !repo.is_empty())?;
        let api_base = api_base
            .filter(|base| !base.is_empty())
            .unwrap_or("https://api.github.com")
            .trim_end_matches('/');
        Some(Self {
            channel,
            version: version.unwrap_or_default().to_owned(),
            commit: commit.unwrap_or_default().to_owned(),
            repo: repo.to_owned(),
            api_base: api_base.to_owned(),
        })
    }

    #[must_use]
    pub fn release_url(&self) -> String {
        let release = match self.channel {
            Channel::Stable => "latest",
            Channel::Latest => "tags/latest",
        };
        format!("{}/repos/{}/releases/{release}", self.api_base, self.repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stable(repo: &str, api: Option<&str>) -> Option<BuildInfo> {
        BuildInfo::from_values(Some("stable"), Some("0.2.0"), Some("abc"), Some(repo), api)
    }

    #[test]
    fn a_build_without_channel_or_repo_never_updates() {
        assert_eq!(
            BuildInfo::from_values(None, Some("0.2.0"), Some("abc"), Some("o/r"), None),
            None
        );
        assert_eq!(
            BuildInfo::from_values(Some("stable"), Some("0.2.0"), Some("abc"), None, None),
            None
        );
        assert_eq!(
            BuildInfo::from_values(Some("stable"), Some("0.2.0"), Some("abc"), Some(""), None),
            None
        );
        assert_eq!(
            BuildInfo::from_values(
                Some("nightly"),
                Some("0.2.0"),
                Some("abc"),
                Some("o/r"),
                None
            ),
            None
        );
    }

    #[test]
    fn the_stable_channel_asks_for_the_latest_full_release_of_the_injected_repo() {
        let build = stable("someone/fork", None).unwrap();
        assert_eq!(
            build.release_url(),
            "https://api.github.com/repos/someone/fork/releases/latest"
        );
    }

    #[test]
    fn the_latest_channel_asks_for_the_latest_tag() {
        let build = BuildInfo::from_values(
            Some("latest"),
            Some("latest"),
            Some("abc"),
            Some("xvilo/soulseek-rs"),
            Some("https://ghe.example.com/api/v3/"),
        )
        .unwrap();
        assert_eq!(build.channel, Channel::Latest);
        assert_eq!(
            build.release_url(),
            "https://ghe.example.com/api/v3/repos/xvilo/soulseek-rs/releases/tags/latest"
        );
    }
}
