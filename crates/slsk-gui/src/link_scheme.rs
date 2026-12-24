//! Making the desktop app the one that opens `seek://` links, for this user
//! only. On macOS the app bundle does it; Windows and Linux ship a bare
//! program, so it registers itself when it starts.

use std::io;
use std::path::Path;

#[cfg(any(not(target_os = "macos"), test))]
use slsk_core::remote::OPEN_LINK;

#[cfg(all(unix, not(target_os = "macos")))]
const DESKTOP_FILE: &str = "org.soulseek-rs.Seek.links.desktop";

/// Only writes when the entry is missing or names another program, so a
/// different choice the user made since stays.
#[cfg(windows)]
pub fn register(exe: &Path) -> io::Result<()> {
    use windows_registry::CURRENT_USER;
    const KEY: &str = r"Software\Classes\seek";
    const COMMAND: &str = r"Software\Classes\seek\shell\open\command";
    let command = windows_command(exe);
    let registered = CURRENT_USER
        .open(COMMAND)
        .and_then(|key| key.get_string(""));
    if registered.is_ok_and(|registered| registered == command) {
        return Ok(());
    }
    let scheme = CURRENT_USER.create(KEY).map_err(io::Error::other)?;
    scheme
        .set_string("", "URL:Seek pairing link")
        .map_err(io::Error::other)?;
    scheme
        .set_string("URL Protocol", "")
        .map_err(io::Error::other)?;
    CURRENT_USER
        .create(COMMAND)
        .and_then(|key| key.set_string("", &command))
        .map_err(io::Error::other)
}

/// Only writes when the entry is missing or names another program, so a
/// different choice the user made since stays.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn register(exe: &Path) -> io::Result<()> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".local/share")))
        .ok_or_else(|| io::Error::other("no home folder"))?;
    let folder = data.join("applications");
    let file = folder.join(DESKTOP_FILE);
    let entry = desktop_entry(exe);
    if std::fs::read_to_string(&file).is_ok_and(|registered| registered == entry) {
        return Ok(());
    }
    std::fs::create_dir_all(&folder)?;
    std::fs::write(&file, entry)?;
    let made_default = std::process::Command::new("xdg-mime")
        .args(["default", DESKTOP_FILE, "x-scheme-handler/seek"])
        .status()
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("xdg-mime ended with {status}")))
            }
        });
    if made_default.is_err() {
        // Left in place, it would look registered at the next start.
        let _ = std::fs::remove_file(&file);
    }
    made_default
}

#[cfg(target_os = "macos")]
pub fn register(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(any(windows, test))]
fn windows_command(exe: &Path) -> String {
    format!(r#""{}" {OPEN_LINK} "%1""#, exe.display())
}

/// The path is quoted for `Exec`, then escaped again as every value in a
/// desktop entry is.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn desktop_entry(exe: &Path) -> String {
    let mut quoted = String::new();
    for letter in exe.display().to_string().chars() {
        match letter {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', letter]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(letter),
        }
    }
    let exec = quoted.replace('\\', r"\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=Seek\nExec=\"{exec}\" {OPEN_LINK} %u\nNoDisplay=true\nMimeType=x-scheme-handler/seek;\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_entry_opens_links_with_this_program() {
        let entry = desktop_entry(Path::new("/opt/my seek/slsk-gui"));
        let lines: Vec<&str> = entry.lines().collect();
        assert_eq!(lines[0], "[Desktop Entry]");
        assert!(lines.contains(&r#"Exec="/opt/my seek/slsk-gui" --open-link %u"#));
        assert!(lines.contains(&"MimeType=x-scheme-handler/seek;"));
        assert!(lines.contains(&"NoDisplay=true"));
    }

    #[test]
    fn odd_characters_in_the_path_are_escaped() {
        let entry = desktop_entry(Path::new(r#"/a"b`c$d\e%f"#));
        assert!(
            entry.contains(r#"Exec="/a\\"b\\`c\\$d\\\\e%%f" --open-link %u"#),
            "{entry}"
        );
    }

    #[test]
    fn the_windows_command_quotes_the_program_and_the_link() {
        assert_eq!(
            windows_command(Path::new(r"C:\My Seek\slsk-gui.exe")),
            r#""C:\My Seek\slsk-gui.exe" --open-link "%1""#
        );
    }
}
