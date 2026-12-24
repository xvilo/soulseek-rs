//! What Lidarr should think a folder sounds like. It reads the quality from
//! words in a release's title, so the labels are spelled the way its parser
//! knows them.

use slsk_core::api::RemoteFile;

const LOSSLESS_CATEGORY: u16 = 3040;
const MP3_CATEGORY: u16 = 3010;
const AUDIO_CATEGORY: u16 = 3000;

/// Any lossless file is better than any lossy one, whose rank is its bitrate.
const LOSSLESS_RANK: u32 = 10_000;

const MP3_STEPS: &[u32] = &[320, 256, 192, 160, 128, 96];
const AAC_STEPS: &[u32] = &[320, 256, 192];
const VORBIS_STEPS: &[u32] = &[500, 320, 256, 224, 192, 160];

/// Bitrates encoders use for constant bitrate. Any other average means the
/// bitrate varies, whether or not the peer says so.
const CONSTANT_BITRATES: &[u32] = &[320, 256, 224, 192, 160, 128, 112, 96];

/// Ordered from worst to best.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Quality {
    rank: u32,
    pub category: u16,
    pub label: String,
}

impl Quality {
    fn lossless(rank: u32, label: &str) -> Self {
        Self {
            rank: LOSSLESS_RANK + rank,
            category: LOSSLESS_CATEGORY,
            label: label.to_owned(),
        }
    }

    fn lossy(category: u16, codec: &str, kbps: Option<u32>, steps: &[u32]) -> Self {
        let step = kbps.and_then(|kbps| steps.iter().find(|&&step| kbps >= step));
        Self {
            rank: kbps.unwrap_or(0),
            category,
            label: match step {
                Some(step) => format!("{codec} {step}"),
                None => codec.to_owned(),
            },
        }
    }
}

/// `None` for anything that isn't music, such as covers and logs.
pub fn of(file: &RemoteFile) -> Option<Quality> {
    let extension = file.file_name().rsplit_once('.')?.1.to_lowercase();
    let kbps = bitrate(file);
    let quality = match extension.as_str() {
        "flac" if file.attributes.bit_depth.is_some_and(|depth| depth >= 24) => {
            Quality::lossless(2, "FLAC 24bit")
        }
        "flac" => Quality::lossless(1, "FLAC"),
        "wv" => Quality::lossless(1, "WavPack"),
        "ape" => Quality::lossless(1, "APE"),
        "wav" => Quality::lossless(0, "WAV"),
        "alac" => Quality::lossless(1, "ALAC"),
        "m4a" if file.attributes.bit_depth.is_some() || kbps.is_some_and(|kbps| kbps > 500) => {
            Quality::lossless(1, "ALAC")
        }
        "m4a" | "aac" => Quality::lossy(AUDIO_CATEGORY, "AAC", kbps, AAC_STEPS),
        "mp3" => mp3(file.attributes.vbr, kbps),
        "ogg" | "oga" => Quality::lossy(AUDIO_CATEGORY, "OGG", kbps, VORBIS_STEPS),
        "opus" => Quality::lossy(AUDIO_CATEGORY, "OPUS", kbps, VORBIS_STEPS),
        "wma" => Quality::lossy(AUDIO_CATEGORY, "WMA", kbps, &[]),
        _ => return None,
    };
    Some(quality)
}

/// The worst quality among `files`: a folder with one bad track isn't as
/// good as the rest of it.
pub fn lowest<'a>(files: impl IntoIterator<Item = &'a RemoteFile>) -> Option<Quality> {
    files.into_iter().filter_map(of).min()
}

fn mp3(vbr: Option<bool>, kbps: Option<u32>) -> Quality {
    let varies = vbr == Some(true) || kbps.is_some_and(|kbps| !CONSTANT_BITRATES.contains(&kbps));
    let mut quality = Quality::lossy(MP3_CATEGORY, "MP3", kbps, MP3_STEPS);
    match kbps {
        Some(220..320) if varies => "MP3 VBR V0".clone_into(&mut quality.label),
        Some(170..220) if varies => "MP3 VBR V2".clone_into(&mut quality.label),
        _ => {}
    }
    quality
}

/// The bitrate the peer gives, or the average that follows from the size and
/// length, snapped to a constant bitrate it's within 2% of.
fn bitrate(file: &RemoteFile) -> Option<u32> {
    if let Some(kbps) = file.attributes.bitrate.filter(|&kbps| kbps > 0) {
        return Some(kbps);
    }
    let seconds = file.attributes.duration_secs.filter(|&secs| secs > 0)?;
    let kbps = u32::try_from(file.size / 125 / u64::from(seconds)).ok()?;
    let nominal = CONSTANT_BITRATES
        .iter()
        .find(|&&nominal| kbps.abs_diff(nominal) * 50 <= nominal);
    Some(nominal.copied().unwrap_or(kbps))
}

#[cfg(test)]
mod tests {
    use slsk_core::api::FileAttributes;

    use super::*;

    fn file(name: &str, attributes: FileAttributes) -> RemoteFile {
        RemoteFile {
            path: format!("Music\\{name}"),
            size: 8_100_000,
            attributes,
        }
    }

    fn label(name: &str, bitrate: Option<u32>, vbr: Option<bool>, depth: Option<u32>) -> String {
        let attributes = FileAttributes {
            bitrate,
            vbr,
            bit_depth: depth,
            ..FileAttributes::default()
        };
        of(&file(name, attributes)).unwrap().label
    }

    #[test]
    fn labels_are_the_words_lidarr_knows() {
        assert_eq!(label("a.FLAC", None, None, Some(16)), "FLAC");
        assert_eq!(label("a.flac", None, None, None), "FLAC");
        assert_eq!(label("a.flac", None, None, Some(24)), "FLAC 24bit");
        assert_eq!(label("a.mp3", Some(320), Some(false), None), "MP3 320");
        assert_eq!(label("a.mp3", Some(320), Some(true), None), "MP3 320");
        assert_eq!(label("a.mp3", Some(245), Some(true), None), "MP3 VBR V0");
        assert_eq!(label("a.mp3", Some(251), None, None), "MP3 VBR V0");
        assert_eq!(label("a.mp3", Some(256), None, None), "MP3 256");
        assert_eq!(label("a.mp3", Some(190), Some(true), None), "MP3 VBR V2");
        assert_eq!(label("a.mp3", Some(140), Some(true), None), "MP3 128");
        assert_eq!(label("a.mp3", None, None, None), "MP3");
        assert_eq!(label("a.m4a", Some(256), None, None), "AAC 256");
        assert_eq!(label("a.m4a", Some(900), None, None), "ALAC");
        assert_eq!(label("a.ogg", Some(330), None, None), "OGG 320");
    }

    #[test]
    fn a_missing_bitrate_follows_from_size_and_length() {
        let attributes = FileAttributes {
            duration_secs: Some(200),
            ..FileAttributes::default()
        };
        assert_eq!(of(&file("a.mp3", attributes)).unwrap().label, "MP3 320");
    }

    #[test]
    fn covers_and_logs_have_no_quality() {
        for name in ["cover.jpg", "rip.log", "folder", "a.flac.txt"] {
            assert_eq!(of(&file(name, FileAttributes::default())), None, "{name}");
        }
    }

    #[test]
    fn the_worst_file_decides() {
        let with = |name, bitrate| {
            file(
                name,
                FileAttributes {
                    bitrate,
                    ..FileAttributes::default()
                },
            )
        };
        let files = [
            with("1.flac", None),
            with("2.mp3", Some(320)),
            with("3.mp3", Some(192)),
            with("cover.jpg", None),
        ];
        let quality = lowest(&files).unwrap();
        assert_eq!(quality.label, "MP3 192");
        assert_eq!(quality.category, 3010);
        assert_eq!(lowest(&files[..1]).unwrap().category, 3040);
        assert_eq!(lowest(&files[3..]), None);
    }
}
