//! Numbers and times as people read them.

use std::time::SystemTime;

use chrono::{DateTime, FixedOffset};
use slsk_proto::types::FileAttributes;

#[must_use]
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let bytes = u128::from(bytes);
    let mut unit_size: u128 = 1024;
    let mut unit = 0;
    while unit + 1 < UNITS.len() && bytes >= unit_size * 1024 {
        unit_size *= 1024;
        unit += 1;
    }
    let tenths = (bytes * 10 + unit_size / 2) / unit_size;
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

#[must_use]
pub fn speed(bytes_per_sec: u64) -> String {
    format!("{}/s", size(bytes_per_sec))
}

#[must_use]
pub fn duration(secs: u32) -> String {
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Bitrate for lossy files, bit depth and sample rate for lossless ones,
/// followed by the length when known.
#[must_use]
pub fn quality(attributes: &FileAttributes) -> String {
    let mut parts = Vec::new();
    if let Some(bitrate) = attributes.bitrate {
        let vbr = if attributes.vbr == Some(true) {
            " VBR"
        } else {
            ""
        };
        parts.push(format!("{bitrate} kbps{vbr}"));
    } else if let Some(rate) = attributes.sample_rate {
        let khz = if rate % 1000 == 0 {
            format!("{}", rate / 1000)
        } else {
            format!("{}.{}", rate / 1000, rate % 1000 / 100)
        };
        match attributes.bit_depth {
            Some(depth) => parts.push(format!("{depth}/{khz} kHz")),
            None => parts.push(format!("{khz} kHz")),
        }
    }
    if let Some(secs) = attributes.duration_secs {
        parts.push(duration(secs));
    }
    parts.join("  ")
}

#[must_use]
pub fn clock_time(time: SystemTime, offset: FixedOffset) -> String {
    DateTime::<chrono::Utc>::from(time)
        .with_timezone(&offset)
        .format("%H:%M")
        .to_string()
}

/// Like "25 Dec 2026 17:04".
#[must_use]
pub fn date_time(time: SystemTime, offset: FixedOffset) -> String {
    DateTime::<chrono::Utc>::from(time)
        .with_timezone(&offset)
        .format("%-d %b %Y %H:%M")
        .to_string()
}

/// Whole percent, never above 100, and 0 for an empty file.
#[must_use]
pub fn percent(done: u64, total: u64) -> u16 {
    if total == 0 {
        return 0;
    }
    let percent = u128::from(done.min(total)) * 100 / u128::from(total);
    u16::try_from(percent).unwrap_or(100)
}

/// 1234567 as "1,234,567".
#[must_use]
pub fn thousands(number: u32) -> String {
    let digits = number.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn sizes_use_binary_units_with_one_decimal() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024 + 300 * 1024), "5.3 MB");
        assert_eq!(size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn speeds_are_sizes_per_second() {
        assert_eq!(speed(0), "0 B/s");
        assert_eq!(speed(2048), "2.0 KB/s");
    }

    #[test]
    fn durations_are_minutes_and_seconds() {
        assert_eq!(duration(5), "0:05");
        assert_eq!(duration(245), "4:05");
        assert_eq!(duration(3725), "1:02:05");
    }

    #[test]
    fn quality_shows_bitrate_or_lossless_details() {
        let mp3 = FileAttributes {
            bitrate: Some(320),
            duration_secs: Some(245),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&mp3), "320 kbps  4:05");
        let vbr = FileAttributes {
            bitrate: Some(245),
            vbr: Some(true),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&vbr), "245 kbps VBR");
        let flac = FileAttributes {
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            duration_secs: Some(60),
            ..FileAttributes::default()
        };
        assert_eq!(quality(&flac), "16/44.1 kHz  1:00");
        assert_eq!(quality(&FileAttributes::default()), "");
    }

    #[test]
    fn clock_time_applies_the_offset() {
        let time = SystemTime::UNIX_EPOCH + Duration::from_mins(13 * 60 + 7);
        assert_eq!(clock_time(time, FixedOffset::east_opt(0).unwrap()), "13:07");
        assert_eq!(
            clock_time(time, FixedOffset::east_opt(3600).unwrap()),
            "14:07"
        );
    }

    #[test]
    fn percent_is_clamped_and_safe_for_empty_files() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(50, 200), 25);
        assert_eq!(percent(300, 200), 100);
    }

    #[test]
    fn thousands_are_grouped_with_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
