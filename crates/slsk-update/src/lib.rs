//! Checks GitHub for a newer Seek release and installs it so the next
//! start runs it. Only builds made by the release workflow know their
//! channel and repository; every other build never checks.

pub mod archive;
pub mod asset;
pub mod build;
mod http;
pub mod install;
pub mod release;
pub mod sums;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::{NamedTempFile, TempDir};

use crate::archive::Format;
use crate::asset::Variant;
use crate::build::{BuildInfo, Channel};
use crate::release::Release;

/// Short enough that a slow GitHub never matters: the app is already
/// running while this happens.
const CHECK_TIMEOUT: Duration = Duration::from_secs(3);
/// The desktop app is tens of megabytes on a possibly slow line.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const STAGING_PREFIX: &str = ".seek-update-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The executable of this process. On Windows it is locked while it
    /// runs, so it is replaced through `self_replace`.
    RunningExecutable(PathBuf),
    Executable(PathBuf),
    /// A macOS `.app`, replaced as a whole.
    AppBundle(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// Installed for the next start. `version` reads like "0.3.0" or
    /// "latest build 1a2b3c4".
    Installed {
        version: String,
    },
}

impl Outcome {
    #[must_use]
    pub fn notice(&self) -> Option<String> {
        match self {
            Self::UpToDate => None,
            Self::Installed { version } => {
                Some(format!("Seek {version} is installed and starts next time."))
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// GitHub couldn't be asked: offline, an outage, a rate limit. Not
    /// worth bothering the user about.
    #[error("Could not check for updates: {0}")]
    Check(String),
    #[error("Could not install the update: {0}")]
    Install(String),
}

impl Error {
    #[must_use]
    pub fn is_quiet(&self) -> bool {
        matches!(self, Self::Check(_))
    }
}

pub struct Updater {
    pub build: BuildInfo,
    pub variant: Variant,
    pub os: String,
    pub arch: String,
    pub target: Target,
    pub check_timeout: Duration,
    pub download_timeout: Duration,
}

impl Updater {
    #[must_use]
    pub fn new(build: BuildInfo, variant: Variant, target: Target) -> Self {
        Self {
            build,
            variant,
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            target,
            check_timeout: CHECK_TIMEOUT,
            download_timeout: DOWNLOAD_TIMEOUT,
        }
    }

    /// The updater for this process, or `None` when it shouldn't update:
    /// a local build, `SEEK_NO_UPDATE` set, or no way to tell where the app
    /// is installed.
    #[must_use]
    pub fn for_running_app(variant: Variant) -> Option<Self> {
        if std::env::var_os("SEEK_NO_UPDATE").is_some_and(|value| !value.is_empty() && value != "0")
        {
            return None;
        }
        let build = BuildInfo::from_env()?;
        // Resolves a symlink such as /usr/local/bin/slsk-tui to the file
        // that has to be replaced.
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let target = match install::app_bundle_of(&exe) {
            Some(bundle) if cfg!(target_os = "macos") && variant == Variant::Gui => {
                Target::AppBundle(bundle)
            }
            _ => Target::RunningExecutable(exe),
        };
        Some(Self::new(build, variant, target))
    }

    pub fn run(&self) -> Result<Outcome, Error> {
        let json = http::get_text(&self.build.release_url(), self.check_timeout)
            .map_err(|error| Error::Check(error.to_string()))?;
        let release = Release::parse(&json).map_err(|error| Error::Check(error.to_string()))?;
        if !release.is_newer_than(&self.build) {
            return Ok(Outcome::UpToDate);
        }
        self.install(&release)
            .map_err(|error| Error::Install(error.to_string()))?;
        Ok(Outcome::Installed {
            version: self.describe(&release),
        })
    }

    fn describe(&self, release: &Release) -> String {
        match self.build.channel {
            Channel::Stable => release.label().to_owned(),
            Channel::Latest => {
                let short: String = release.target_commitish.chars().take(7).collect();
                format!("latest build {short}")
            }
        }
    }

    fn install(&self, release: &Release) -> io::Result<()> {
        let name = asset::asset_name(self.variant, release.label(), &self.os, &self.arch)
            .ok_or_else(|| {
                not_found(format!("no release is made for {} {}", self.os, self.arch))
            })?;
        let asset = release
            .asset(&name)
            .ok_or_else(|| not_found(format!("{name} is not in the release")))?;
        let sums_asset = release
            .asset("SHA256SUMS")
            .ok_or_else(|| not_found("SHA256SUMS is not in the release".into()))?;

        // Created first, so a folder Seek can't write to fails before
        // anything is downloaded.
        let folder = self.staging_folder()?;
        remove_leftovers(folder);
        let mut archive = NamedTempFile::with_prefix_in(STAGING_PREFIX, folder)
            .map_err(|error| cannot_write(folder, &error))?;

        let mut sums_text = Vec::new();
        http::download(
            &sums_asset.browser_download_url,
            self.download_timeout,
            &mut sums_text,
        )
        .map_err(io::Error::other)?;
        let sums = sums::parse(&String::from_utf8_lossy(&sums_text));
        let expected = sums
            .get(&name)
            .ok_or_else(|| not_found(format!("SHA256SUMS has no line for {name}")))?;
        let actual = http::download(
            &asset.browser_download_url,
            self.download_timeout,
            archive.as_file_mut(),
        )
        .map_err(io::Error::other)?;
        if !sums::matches(expected, &actual) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{name} does not match its checksum"),
            ));
        }

        match &self.target {
            Target::AppBundle(bundle) => install_bundle(archive.path(), bundle),
            Target::Executable(exe) | Target::RunningExecutable(exe) => {
                let mut staged = NamedTempFile::with_prefix_in(STAGING_PREFIX, folder)?;
                let binary = asset::binary_name(self.variant, &self.os);
                let format = if self.os == "windows" {
                    Format::Zip
                } else {
                    Format::TarGz
                };
                archive::extract_file(archive.path(), format, &binary, staged.as_file_mut())?;
                staged.as_file_mut().sync_all()?;
                let staged = staged.into_temp_path();
                if matches!(self.target, Target::RunningExecutable(_)) {
                    install::make_executable(&staged)?;
                    self_replace::self_replace(&staged)?;
                } else {
                    install::replace_file(&staged, exe)?;
                }
                install::strip_quarantine(exe);
                update_seekd_beside(archive.path(), format, folder, &self.os);
                Ok(())
            }
        }
    }

    fn staging_folder(&self) -> io::Result<&Path> {
        let (Target::AppBundle(path) | Target::Executable(path) | Target::RunningExecutable(path)) =
            &self.target;
        path.parent()
            .ok_or_else(|| not_found(format!("{} has no folder", path.display())))
    }
}

/// The apps start the `seekd` that sits next to them, so it is updated
/// along with them when the download has one. It may be running, which
/// Windows won't let it be replaced while; then it stays as it was until
/// the next update.
fn update_seekd_beside(archive: &Path, format: Format, folder: &Path, os: &str) {
    let name = if os == "windows" {
        "seekd.exe"
    } else {
        "seekd"
    };
    let target = folder.join(name);
    if !target.is_file() {
        return;
    }
    let Ok(mut staged) = NamedTempFile::with_prefix_in(STAGING_PREFIX, folder) else {
        return;
    };
    if archive::extract_file(archive, format, name, staged.as_file_mut()).is_err()
        || staged.as_file_mut().sync_all().is_err()
    {
        return;
    }
    let staged = staged.into_temp_path();
    // A running seekd.exe can't be replaced on Windows, but it can be
    // renamed, so the old copy steps aside first.
    let aside = folder.join(format!("{name}.old"));
    let _ = std::fs::remove_file(&aside);
    let _ = std::fs::rename(&target, &aside);
    if install::replace_file(&staged, &target).is_ok() {
        install::strip_quarantine(&target);
        let _ = std::fs::remove_file(&aside);
    } else {
        let _ = std::fs::rename(&aside, &target);
    }
}

fn install_bundle(archive: &Path, bundle: &Path) -> io::Result<()> {
    let folder = bundle.parent().unwrap_or(Path::new("."));
    let staging = TempDir::with_prefix_in(STAGING_PREFIX, folder)?;
    archive::unpack_tar_gz(archive, staging.path())?;
    let new_bundle = std::fs::read_dir(staging.path())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .ok_or_else(|| not_found("the download has no .app".into()))?;
    install::swap_bundle(&new_bundle, bundle)?;
    install::strip_quarantine(bundle);
    Ok(())
}

/// Quitting Seek mid-download stops the update thread before it can clean
/// up, which would otherwise leave a partial download behind each time.
fn remove_leftovers(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGING_PREFIX)
        {
            continue;
        }
        let path = entry.path();
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

fn not_found(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, message)
}

fn cannot_write(folder: &Path, error: &io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("Seek can't write to {}: {error}", folder.display()),
    )
}
