use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::AudioFile;
use lofty::probe::Probe;
use lofty::properties::FileProperties;
use slsk_proto::types::FileAttributes;

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "wav", "aif", "aiff", "aifc",
];

/// Whether a file is worth opening to read bitrate, duration and so on.
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// Reads audio properties. Anything lofty can't parse just gets no attributes,
/// because a broken tag must never keep a file out of our shares.
pub fn read_attributes(path: &Path) -> FileAttributes {
    read_properties(path).map_or_else(FileAttributes::default, |properties| {
        to_attributes(&properties)
    })
}

fn read_properties(path: &Path) -> Option<FileProperties> {
    let options = ParseOptions::new().read_tags(false).read_cover_art(false);
    let file = Probe::open(path).ok()?.options(options).read().ok()?;
    Some(file.properties().clone())
}

/// lofty can't tell us whether an MP3 is VBR, so `vbr` stays unset.
fn to_attributes(properties: &FileProperties) -> FileAttributes {
    let seconds = properties.duration().as_secs();
    FileAttributes {
        bitrate: properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .filter(|&bitrate| bitrate > 0),
        duration_secs: u32::try_from(seconds)
            .ok()
            .filter(|_| !properties.duration().is_zero()),
        vbr: None,
        sample_rate: properties.sample_rate().filter(|&rate| rate > 0),
        bit_depth: properties
            .bit_depth()
            .map(u32::from)
            .filter(|&depth| depth > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::wav_bytes;

    #[test]
    fn recognises_audio_extensions_case_insensitively() {
        assert!(is_audio_file(Path::new("a/01.FLAC")));
        assert!(is_audio_file(Path::new("song.mp3")));
        assert!(is_audio_file(Path::new("x.opus")));
        assert!(!is_audio_file(Path::new("cover.jpg")));
        assert!(!is_audio_file(Path::new("README")));
    }

    #[test]
    fn reads_wav_properties() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        std::fs::write(&path, wav_bytes(2, 8000)).unwrap();

        let attributes = read_attributes(&path);
        assert_eq!(attributes.duration_secs, Some(2));
        assert_eq!(attributes.sample_rate, Some(8000));
        assert_eq!(attributes.bit_depth, Some(16));
        assert_eq!(attributes.bitrate, Some(128));
    }

    #[test]
    fn unreadable_audio_gets_no_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.flac");
        std::fs::write(&path, b"not really flac").unwrap();

        assert_eq!(read_attributes(&path), FileAttributes::default());
    }
}
