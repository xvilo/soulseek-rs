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

    #[must_use]
    pub fn short_commit(&self) -> &str {
        self.commit.get(..7).unwrap_or(&self.commit)
    }

    /// The commit's page on the GitHub (Enterprise) web host behind `api_base`.
    #[must_use]
    pub fn commit_url(&self) -> Option<String> {
        if self.commit.is_empty() {
            return None;
        }
        let web = match self.api_base.as_str() {
            "https://api.github.com" => "https://github.com",
            base => base.strip_suffix("/api/v3").unwrap_or(base),
        };
        Some(format!("{web}/{}/commit/{}", self.repo, self.commit))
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

    #[test]
    fn the_commit_links_to_its_page_on_the_web_host() {
        let commit = "ff79bd79ed1cdc4ad14534f39935c6b099745e11";
        let github =
            BuildInfo::from_values(Some("latest"), None, Some(commit), Some("o/r"), None).unwrap();
        assert_eq!(github.short_commit(), "ff79bd7");
        assert_eq!(
            github.commit_url().as_deref(),
            Some("https://github.com/o/r/commit/ff79bd79ed1cdc4ad14534f39935c6b099745e11")
        );

        let enterprise = BuildInfo::from_values(
            Some("latest"),
            None,
            Some("abc"),
            Some("o/r"),
            Some("https://ghe.example.com/api/v3"),
        )
        .unwrap();
        assert_eq!(enterprise.short_commit(), "abc");
        assert_eq!(
            enterprise.commit_url().as_deref(),
            Some("https://ghe.example.com/o/r/commit/abc")
        );

        let without =
            BuildInfo::from_values(Some("stable"), Some("1.0.0"), None, Some("o/r"), None).unwrap();
        assert_eq!(without.commit_url(), None);
    }
}
