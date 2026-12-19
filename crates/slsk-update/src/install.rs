//! Putting a verified download in place of the installed app. Every step
//! works on a copy next to the target and ends in a rename, so an
//! interrupted update leaves the old app as it was.

use std::io;
use std::path::{Path, PathBuf};

/// The `Seek.app` a running `…/Seek.app/Contents/MacOS/slsk-gui` lives in.
#[must_use]
pub fn app_bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    is_bundle.then(|| bundle.to_path_buf())
}

/// Moves `staged` over `target`, made executable. Only for a file that is
/// not running on Windows; the running app goes through `self_replace`.
pub fn replace_file(staged: &Path, target: &Path) -> io::Result<()> {
    make_executable(staged)?;
    std::fs::rename(staged, target)
}

/// Swaps `new_bundle` in for `bundle`, keeping the old one aside until the
/// new one is in place.
pub fn swap_bundle(new_bundle: &Path, bundle: &Path) -> io::Result<()> {
    if !new_bundle.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not in the download", new_bundle.display()),
        ));
    }
    let mut old = bundle.as_os_str().to_owned();
    old.push(".old");
    let old = PathBuf::from(old);
    if old.exists() {
        std::fs::remove_dir_all(&old)?;
    }
    std::fs::rename(bundle, &old)?;
    if let Err(error) = std::fs::rename(new_bundle, bundle) {
        let _ = std::fs::rename(&old, bundle);
        return Err(error);
    }
    // The running app already has its binary mapped, so deleting the old
    // copy doesn't disturb it.
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Files a quarantined app writes can inherit its quarantine flag, which
/// would make macOS block the new version on its first start.
pub fn strip_quarantine(path: &Path) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(path)
            .output();
    }
}

#[cfg(unix)]
pub fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
pub fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_bundle_is_found_from_its_executable() {
        assert_eq!(
            app_bundle_of(Path::new("/Applications/Seek.app/Contents/MacOS/slsk-gui")),
            Some(PathBuf::from("/Applications/Seek.app"))
        );
        assert_eq!(app_bundle_of(Path::new("/usr/local/bin/slsk-gui")), None);
        assert_eq!(app_bundle_of(Path::new("/x/Contents/MacOS/slsk-gui")), None);
    }

    #[test]
    fn a_file_is_replaced_and_made_executable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("slsk-tui");
        let staged = dir.path().join(".staged");
        fs::write(&target, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        replace_file(&staged, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!staged.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&target).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
    }

    fn fake_bundle(path: &Path, marker: &str) {
        let macos = path.join("Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        fs::write(macos.join("slsk-gui"), marker).unwrap();
    }

    #[test]
    fn a_bundle_is_swapped_and_the_old_one_removed() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Seek.app");
        let new = dir.path().join("staging/Seek.app");
        fake_bundle(&bundle, "old");
        fake_bundle(&new, "new");
        // Left over from an update that was interrupted.
        fake_bundle(&dir.path().join("Seek.app.old"), "older");

        swap_bundle(&new, &bundle).unwrap();

        assert_eq!(
            fs::read_to_string(bundle.join("Contents/MacOS/slsk-gui")).unwrap(),
            "new"
        );
        assert!(!dir.path().join("Seek.app.old").exists());
        assert!(!new.exists());
    }

    #[test]
    fn a_failed_swap_keeps_the_old_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Seek.app");
        fake_bundle(&bundle, "old");
        let missing = dir.path().join("staging/Seek.app");

        assert!(swap_bundle(&missing, &bundle).is_err());

        assert_eq!(
            fs::read_to_string(bundle.join("Contents/MacOS/slsk-gui")).unwrap(),
            "old"
        );
    }
}
