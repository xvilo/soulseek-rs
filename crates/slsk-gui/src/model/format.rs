//! Turning numbers from the engine into the short strings the UI shows.

use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use slsk_core::api::{QualityTier, RemoteFile};
use slsk_proto::types::FileAttributes;

const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];

#[allow(clippy::cast_precision_loss, reason = "one decimal is shown")]
pub fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// "19.3 of 36.2 MB": both amounts in the unit of the total, so the
/// unit is said once.
#[allow(clippy::cast_precision_loss, reason = "one decimal is shown")]
pub fn size_of(done: u64, total: u64) -> String {
    if total < 1024 {
        return format!("{done} of {total} B");
    }
    let mut divisor = 1024.0;
    let mut unit = 0;
    while total as f64 / divisor >= 1024.0 && unit < UNITS.len() - 1 {
        divisor *= 1024.0;
        unit += 1;
    }
    format!(
        "{:.1} of {:.1} {}",
        done as f64 / divisor,
        total as f64 / divisor,
        UNITS[unit]
    )
}

pub fn speed(bytes_per_sec: u64) -> String {
    format!("{}/s", size(bytes_per_sec))
}

pub fn duration(total_secs: u32) -> String {
    let hours = total_secs / 3600;
    let minutes = total_secs % 3600 / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// Lossy files are described by bitrate, lossless ones by sample rate and
/// bit depth, because that is what people compare them by.
pub fn quality(attributes: &FileAttributes) -> String {
    let mut parts = Vec::new();
    if let Some(sample_rate) = attributes.sample_rate {
        let khz = f64::from(sample_rate) / 1000.0;
        match attributes.bit_depth {
            Some(depth) => parts.push(format!("{khz} kHz / {depth} bit")),
            None => parts.push(format!("{khz} kHz")),
        }
    } else if let Some(bitrate) = attributes.bitrate {
        if attributes.vbr == Some(true) {
            parts.push(format!("{bitrate} kbps VBR"));
        } else {
            parts.push(format!("{bitrate} kbps"));
        }
    }
    if let Some(secs) = attributes.duration_secs {
        parts.push(duration(secs));
    }
    parts.join(" · ")
}

/// The short label in a quality chip: the format, then the bit depth and
/// sample rate for lossless files or the bitrate for lossy ones. VBR files
/// are named by the LAME preset their average bitrate points to.
pub fn quality_chip(file: &RemoteFile) -> String {
    let extension = file
        .path
        .rsplit_once('.')
        .map_or_else(String::new, |(_, extension)| extension.to_uppercase());
    let attributes = &file.attributes;
    let detail = match file.quality_tier() {
        QualityTier::Lossless => match (attributes.bit_depth, attributes.sample_rate) {
            (Some(depth), Some(rate)) => Some(format!("{depth}/{}", f64::from(rate) / 1000.0)),
            (None, Some(rate)) => Some(format!("{}", f64::from(rate) / 1000.0)),
            _ => None,
        },
        QualityTier::High | QualityTier::Low => {
            let bitrate = attributes.bitrate.unwrap_or_default();
            Some(match (attributes.vbr == Some(true), bitrate) {
                (true, 220..) => "V0".to_owned(),
                (true, 170..) => "V2".to_owned(),
                (true, _) => format!("VBR {bitrate}"),
                (false, _) => bitrate.to_string(),
            })
        }
        QualityTier::Unknown => None,
    };
    match detail {
        Some(detail) if extension.is_empty() => detail,
        Some(detail) => format!("{extension} {detail}"),
        None => extension,
    }
}

pub fn clock(time: SystemTime, zone: &TimeZone) -> String {
    Timestamp::try_from(time).map_or_else(
        |_| String::new(),
        |timestamp| {
            timestamp
                .to_zoned_datetime(zone.clone())
                .strftime("%H:%M")
                .to_string()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_chips_name_the_format_and_its_quality() {
        let file = |path: &str, attributes| RemoteFile {
            path: path.into(),
            size: 1,
            attributes,
        };
        let lossless = |bit_depth, sample_rate| FileAttributes {
            bit_depth,
            sample_rate,
            ..FileAttributes::default()
        };
        let lossy = |bitrate, vbr| FileAttributes {
            bitrate: Some(bitrate),
            vbr: Some(vbr),
            ..FileAttributes::default()
        };
        let cases = [
            (
                file("a.flac", lossless(Some(24), Some(96_000))),
                "FLAC 24/96",
            ),
            (
                file("a.flac", lossless(Some(16), Some(44_100))),
                "FLAC 16/44.1",
            ),
            (file("a.flac", lossless(None, Some(48_000))), "FLAC 48"),
            (file("a.flac", FileAttributes::default()), "FLAC"),
            (file("a.mp3", lossy(320, false)), "MP3 320"),
            (file("a.mp3", lossy(245, true)), "MP3 V0"),
            (file("a.mp3", lossy(190, true)), "MP3 V2"),
            (file("a.mp3", lossy(130, true)), "MP3 VBR 130"),
            (file("a.mp3", lossy(128, false)), "MP3 128"),
            (file("noext", lossy(128, false)), "128"),
            (file("a.ogg", FileAttributes::default()), "OGG"),
        ];
        for (file, label) in cases {
            assert_eq!(quality_chip(&file), label, "{}", file.path);
        }
    }

    #[test]
    fn sizes_use_binary_units_with_one_decimal() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024 + 300 * 1024), "5.3 MB");
        assert_eq!(size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn partial_sizes_name_the_unit_once() {
        assert_eq!(size_of(20_237_517, 37_958_451), "19.3 of 36.2 MB");
        assert_eq!(size_of(0, 2048), "0.0 of 2.0 KB");
        assert_eq!(size_of(10, 500), "10 of 500 B");
    }

    #[test]
    fn speeds_are_sizes_per_second() {
        assert_eq!(speed(0), "0 B/s");
        assert_eq!(speed(2 * 1024 * 1024), "2.0 MB/s");
    }

    #[test]
    fn durations_show_hours_only_when_needed() {
        assert_eq!(duration(0), "0:00");
        assert_eq!(duration(187), "3:07");
        assert_eq!(duration(3723), "1:02:03");
    }

    #[test]
    fn quality_shows_bitrate_or_lossless_details_and_length() {
        let mp3 = FileAttributes {
            bitrate: Some(320),
            duration_secs: Some(252),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&mp3), "320 kbps · 4:12");

        let vbr = FileAttributes {
            bitrate: Some(245),
            vbr: Some(true),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&vbr), "245 kbps VBR");

        let flac = FileAttributes {
            sample_rate: Some(44_100),
            bit_depth: Some(24),
            duration_secs: Some(60),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&flac), "44.1 kHz / 24 bit · 1:00");

        assert_eq!(quality(&FileAttributes::default()), "");
    }

    #[test]
    fn clock_shows_hours_and_minutes_in_the_given_zone() {
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_mins(13 * 60 + 5);
        assert_eq!(clock(time, &TimeZone::UTC), "13:05");
    }
}
