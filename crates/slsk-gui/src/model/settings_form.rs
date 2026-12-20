//! The text fields on the settings screen: what each shows and how typed
//! text is checked and written back into `Settings`.

use slsk_config::paths::Paths;
use slsk_config::settings::{Downloads, Settings, SettingsFiles};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    ServerHost,
    ServerPort,
    ListenPort,
    UploadSlots,
    MaxUploadKibS,
    MaxDownloadKibS,
    MaxQueuedFiles,
}

impl Field {
    pub const ALL: [Self; 7] = [
        Self::ServerHost,
        Self::ServerPort,
        Self::ListenPort,
        Self::UploadSlots,
        Self::MaxUploadKibS,
        Self::MaxDownloadKibS,
        Self::MaxQueuedFiles,
    ];
}

/// What a field holds decides its width: a port or a count needs a few
/// digits, a host name a few dozen characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldSize {
    Number,
    Text,
}

impl Field {
    pub fn size(self) -> FieldSize {
        match self {
            Self::ServerHost => FieldSize::Text,
            _ => FieldSize::Number,
        }
    }
}

/// The folders downloads go to. Settings that never went through loading
/// (as in the demo) can hold empty paths, which loading would replace with
/// the defaults, so the defaults are what the page shows.
pub fn effective_download_folders(settings: &Settings, paths: Option<&Paths>) -> Downloads {
    let mut settings = settings.clone();
    if let Some(paths) = paths {
        settings.fill_path_defaults(paths);
    }
    settings.downloads
}

pub fn field_text(settings: &Settings, field: Field) -> String {
    let optional = |value: Option<u32>| value.map_or_default(|v| v.to_string());
    match field {
        Field::ServerHost => settings.network.server_host.clone(),
        Field::ServerPort => settings.network.server_port.to_string(),
        Field::ListenPort => settings.network.listen_port.to_string(),
        Field::UploadSlots => settings.limits.upload_slots.to_string(),
        Field::MaxUploadKibS => optional(settings.limits.max_upload_kib_s),
        Field::MaxDownloadKibS => optional(settings.limits.max_download_kib_s),
        Field::MaxQueuedFiles => settings.limits.max_queued_files_per_user.to_string(),
    }
}

fn port(text: &str) -> Result<u16, String> {
    match text.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err("Enter a port from 1 to 65535.".into()),
    }
}

fn count(text: &str, min: u32, max: u32) -> Result<u32, String> {
    match text.parse::<u32>() {
        Ok(value) if (min..=max).contains(&value) => Ok(value),
        _ => Err(format!("Enter a number from {min} to {max}.")),
    }
}

fn speed_limit(text: &str) -> Result<Option<u32>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    count(text, 1, u32::MAX).map(Some)
}

/// Leaves `settings` untouched and explains the problem when `text` isn't valid.
pub fn apply_field(settings: &mut Settings, field: Field, text: &str) -> Result<(), String> {
    let text = text.trim();
    match field {
        Field::ServerHost => {
            if text.is_empty() {
                return Err("Enter a server address.".into());
            }
            text.clone_into(&mut settings.network.server_host);
        }
        Field::ServerPort => settings.network.server_port = port(text)?,
        Field::ListenPort => settings.network.listen_port = port(text)?,
        Field::UploadSlots => settings.limits.upload_slots = count(text, 1, 50)?,
        Field::MaxUploadKibS => settings.limits.max_upload_kib_s = speed_limit(text)?,
        Field::MaxDownloadKibS => settings.limits.max_download_kib_s = speed_limit(text)?,
        Field::MaxQueuedFiles => {
            settings.limits.max_queued_files_per_user = count(text, 1, 100_000)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_download_folders_show_their_defaults() {
        let root = std::env::temp_dir();
        let paths = Paths::under(&root.join("seek"));
        let mut settings = Settings::default();
        settings.downloads.folder = root.join("music");
        let shown = effective_download_folders(&settings, Some(&paths));
        assert_eq!(shown.folder, root.join("music"));
        assert!(shown.incomplete_folder.starts_with(root.join("seek")));
    }

    #[test]
    fn every_field_round_trips_its_own_text() {
        let mut settings = Settings::default();
        settings.network.server_host = "server.example.org".into();
        settings.limits.max_upload_kib_s = Some(512);
        for field in Field::ALL {
            let before = settings.clone();
            let text = field_text(&settings, field);
            apply_field(&mut settings, field, &text).unwrap();
            assert_eq!(settings, before, "{field:?}");
        }
    }

    #[test]
    fn numbers_are_parsed_and_checked() {
        let mut settings = Settings::default();
        apply_field(&mut settings, Field::ListenPort, " 50000 ").unwrap();
        assert_eq!(settings.network.listen_port, 50000);
        assert!(apply_field(&mut settings, Field::ListenPort, "70000").is_err());
        assert!(apply_field(&mut settings, Field::ServerPort, "0").is_err());
        assert!(apply_field(&mut settings, Field::UploadSlots, "abc").is_err());
        assert!(apply_field(&mut settings, Field::UploadSlots, "0").is_err());
        assert_eq!(settings.network.listen_port, 50000);
    }

    #[test]
    fn empty_speed_limit_means_unlimited() {
        let mut settings = Settings::default();
        apply_field(&mut settings, Field::MaxDownloadKibS, "800").unwrap();
        assert_eq!(settings.limits.max_download_kib_s, Some(800));
        apply_field(&mut settings, Field::MaxDownloadKibS, "").unwrap();
        assert_eq!(settings.limits.max_download_kib_s, None);
        assert_eq!(field_text(&settings, Field::MaxDownloadKibS), "");
    }

    #[test]
    fn server_host_cannot_be_blank() {
        let mut settings = Settings::default();
        assert!(apply_field(&mut settings, Field::ServerHost, "  ").is_err());
        apply_field(&mut settings, Field::ServerHost, " example.org ").unwrap();
        assert_eq!(settings.network.server_host, "example.org");
    }
}
