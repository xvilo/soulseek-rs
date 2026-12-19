//! Which release asset fits this machine, matching the names the release
//! workflow gives them: `seek-{gui|tui}-{version}-{platform}.{zip|tar.gz}`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Gui,
    Tui,
}

impl Variant {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Gui => "gui",
            Self::Tui => "tui",
        }
    }
}

/// `os` and `arch` as in `std::env::consts`.
#[must_use]
pub fn platform(os: &str, arch: &str) -> Option<String> {
    match (os, arch) {
        ("macos", "x86_64" | "aarch64") => Some("macos-universal".into()),
        ("windows" | "linux", "x86_64" | "aarch64") => Some(format!("{os}-{arch}")),
        _ => None,
    }
}

#[must_use]
pub fn asset_name(variant: Variant, label: &str, os: &str, arch: &str) -> Option<String> {
    let platform = platform(os, arch)?;
    let extension = if os == "windows" { "zip" } else { "tar.gz" };
    Some(format!(
        "seek-{}-{label}-{platform}.{extension}",
        variant.name()
    ))
}

/// The executable's name inside the archive.
#[must_use]
pub fn binary_name(variant: Variant, os: &str) -> String {
    let suffix = if os == "windows" { ".exe" } else { "" };
    format!("slsk-{}{suffix}", variant.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_released_platform_has_an_asset_for_both_apps() {
        let cases = [
            ("macos", "aarch64", "macos-universal", "tar.gz"),
            ("macos", "x86_64", "macos-universal", "tar.gz"),
            ("windows", "x86_64", "windows-x86_64", "zip"),
            ("windows", "aarch64", "windows-aarch64", "zip"),
            ("linux", "x86_64", "linux-x86_64", "tar.gz"),
            ("linux", "aarch64", "linux-aarch64", "tar.gz"),
        ];
        for (os, arch, platform, ext) in cases {
            for variant in [Variant::Gui, Variant::Tui] {
                assert_eq!(
                    asset_name(variant, "0.3.0", os, arch).as_deref(),
                    Some(format!("seek-{}-0.3.0-{platform}.{ext}", variant.name()).as_str()),
                    "{os} {arch} {variant:?}"
                );
            }
        }
        assert_eq!(
            asset_name(Variant::Tui, "latest", "linux", "x86_64").as_deref(),
            Some("seek-tui-latest-linux-x86_64.tar.gz")
        );
    }

    #[test]
    fn platforms_without_a_release_have_no_asset() {
        assert_eq!(asset_name(Variant::Tui, "0.3.0", "freebsd", "x86_64"), None);
        assert_eq!(asset_name(Variant::Gui, "0.3.0", "linux", "riscv64"), None);
    }

    #[test]
    fn windows_binaries_end_in_exe() {
        assert_eq!(binary_name(Variant::Gui, "windows"), "slsk-gui.exe");
        assert_eq!(binary_name(Variant::Tui, "linux"), "slsk-tui");
        assert_eq!(binary_name(Variant::Tui, "macos"), "slsk-tui");
    }
}
