//! Grouping transfers by user and describing their state.

use std::collections::BTreeMap;

use slsk_core::api::{Direction, Transfer, TransferId, TransferState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferGroup {
    pub username: String,
    pub transfers: Vec<TransferId>,
    pub bytes_per_sec: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Active,
    Success,
    Warning,
    Danger,
}

/// The state filter next to the direction switch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransferFilter {
    #[default]
    All,
    Active,
    Queued,
    Done,
    Failed,
}

impl TransferFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Active,
        Self::Queued,
        Self::Done,
        Self::Failed,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Active",
            Self::Queued => "Queued",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }

    /// Paused and connecting transfers count as active: they are started
    /// and not finished, and resuming one is done from that list.
    pub fn matches(self, state: &TransferState) -> bool {
        match self {
            Self::All => true,
            Self::Active => matches!(
                state,
                TransferState::Connecting
                    | TransferState::InProgress { .. }
                    | TransferState::Paused
            ),
            Self::Queued => matches!(state, TransferState::Queued { .. }),
            Self::Done => *state == TransferState::Completed,
            Self::Failed => matches!(state, TransferState::Failed { .. }),
        }
    }
}

fn speed_of(state: &TransferState) -> u64 {
    match state {
        TransferState::InProgress { bytes_per_sec } => *bytes_per_sec,
        _ => 0,
    }
}

/// Groups are sorted by username; transfers inside keep their id order,
/// which is the order they were added in.
pub fn groups(
    transfers: &BTreeMap<TransferId, Transfer>,
    direction: Direction,
    filter: TransferFilter,
) -> Vec<TransferGroup> {
    let mut by_user: BTreeMap<&str, TransferGroup> = BTreeMap::new();
    for transfer in transfers
        .values()
        .filter(|t| t.direction == direction && filter.matches(&t.state))
    {
        let group = by_user
            .entry(transfer.username.as_str())
            .or_insert_with(|| TransferGroup {
                username: transfer.username.clone(),
                transfers: Vec::new(),
                bytes_per_sec: 0,
            });
        group.transfers.push(transfer.id);
        group.bytes_per_sec += speed_of(&transfer.state);
    }
    by_user.into_values().collect()
}

/// The running transfer the deck names: the fastest one, plus how many
/// others are running.
pub fn leading_transfer(transfers: &BTreeMap<TransferId, Transfer>) -> Option<(&Transfer, usize)> {
    let running: Vec<&Transfer> = transfers
        .values()
        .filter(|t| matches!(t.state, TransferState::InProgress { .. }))
        .collect();
    let leader = running.iter().max_by_key(|t| speed_of(&t.state)).copied()?;
    Some((leader, running.len() - 1))
}

/// Below this, a trace stays near the bottom instead of blowing a trickle
/// up to full height.
const SPARKLINE_FLOOR: u64 = 1024;

/// Heights from 0.0 to 1.0 for the newest `count` samples. The scale sits a
/// quarter above the average, so a steady speed draws at 80% and a spike
/// still reaches the top.
#[allow(clippy::cast_precision_loss, reason = "a sparkline needs no precision")]
pub fn sparkline(samples: &[u64], count: usize) -> Vec<f32> {
    let recent = &samples[samples.len().saturating_sub(count)..];
    if recent.is_empty() {
        return Vec::new();
    }
    let peak = recent.iter().copied().max().unwrap_or(0) as f32;
    let average = recent.iter().sum::<u64>() as f32 / recent.len() as f32;
    let scale = peak.max(average * 1.25).max(SPARKLINE_FLOOR as f32);
    recent.iter().map(|&sample| sample as f32 / scale).collect()
}

/// From 0.0 to 1.0. A zero-byte file counts as done once completed.
#[allow(
    clippy::cast_precision_loss,
    reason = "a progress bar needs no precision"
)]
pub fn progress(transfer: &Transfer) -> f32 {
    if transfer.state == TransferState::Completed {
        return 1.0;
    }
    if transfer.file.size == 0 {
        return 0.0;
    }
    (transfer.bytes_done as f32 / transfer.file.size as f32).clamp(0.0, 1.0)
}

pub fn state_label(state: &TransferState) -> String {
    match state {
        TransferState::Queued { place: Some(place) } => format!("Queued (#{place})"),
        TransferState::Queued { place: None } => "Queued".into(),
        TransferState::Connecting => "Connecting".into(),
        TransferState::InProgress { bytes_per_sec } => super::format::speed(*bytes_per_sec),
        TransferState::Paused => "Paused".into(),
        TransferState::Completed => "Finished".into(),
        TransferState::Failed { reason } => format!("Failed: {reason}"),
    }
}

pub fn state_tone(state: &TransferState) -> Tone {
    match state {
        TransferState::Queued { .. } => Tone::Warning,
        TransferState::Connecting | TransferState::Paused => Tone::Normal,
        TransferState::InProgress { .. } => Tone::Active,
        TransferState::Completed => Tone::Success,
        TransferState::Failed { .. } => Tone::Danger,
    }
}

pub fn can_pause(state: &TransferState) -> bool {
    matches!(
        state,
        TransferState::Queued { .. } | TransferState::Connecting | TransferState::InProgress { .. }
    )
}

pub fn can_resume(state: &TransferState) -> bool {
    *state == TransferState::Paused
}

pub fn can_retry(state: &TransferState) -> bool {
    matches!(state, TransferState::Failed { .. })
}

#[cfg(test)]
mod tests {
    use slsk_core::api::RemoteFile;
    use slsk_proto::types::FileAttributes;

    use super::*;

    fn transfer(id: u64, user: &str, direction: Direction, state: TransferState) -> Transfer {
        Transfer {
            id: TransferId(id),
            direction,
            username: user.into(),
            file: RemoteFile {
                path: "Music\\a.mp3".into(),
                size: 1000,
                attributes: FileAttributes::default(),
            },
            local_path: "/tmp/a.mp3".into(),
            bytes_done: 250,
            state,
        }
    }

    fn map(list: Vec<Transfer>) -> BTreeMap<TransferId, Transfer> {
        list.into_iter().map(|t| (t.id, t)).collect()
    }

    #[test]
    fn groups_split_by_direction_and_sort_by_user() {
        let active = TransferState::InProgress { bytes_per_sec: 10 };
        let transfers = map(vec![
            transfer(1, "zed", Direction::Download, active.clone()),
            transfer(2, "amy", Direction::Download, TransferState::Paused),
            transfer(3, "zed", Direction::Download, active.clone()),
            transfer(4, "amy", Direction::Upload, active),
        ]);
        let downloads = groups(&transfers, Direction::Download, TransferFilter::All);
        assert_eq!(downloads.len(), 2);
        assert_eq!(downloads[0].username, "amy");
        assert_eq!(downloads[0].bytes_per_sec, 0);
        assert_eq!(downloads[1].transfers, [TransferId(1), TransferId(3)]);
        assert_eq!(downloads[1].bytes_per_sec, 20);
        assert_eq!(
            groups(&transfers, Direction::Upload, TransferFilter::All).len(),
            1
        );
        let active = groups(&transfers, Direction::Download, TransferFilter::Active);
        assert_eq!(active.len(), 2);
        assert_eq!(
            groups(&transfers, Direction::Download, TransferFilter::Done),
            []
        );
    }

    #[test]
    fn every_state_belongs_to_exactly_one_filter() {
        let cases = [
            (
                TransferState::Queued { place: None },
                TransferFilter::Queued,
            ),
            (TransferState::Connecting, TransferFilter::Active),
            (
                TransferState::InProgress { bytes_per_sec: 1 },
                TransferFilter::Active,
            ),
            (TransferState::Paused, TransferFilter::Active),
            (TransferState::Completed, TransferFilter::Done),
            (
                TransferState::Failed {
                    reason: String::new(),
                },
                TransferFilter::Failed,
            ),
        ];
        for (state, home) in cases {
            assert!(TransferFilter::All.matches(&state));
            for filter in &TransferFilter::ALL[1..] {
                assert_eq!(
                    filter.matches(&state),
                    *filter == home,
                    "{state:?} {filter:?}"
                );
            }
        }
    }

    #[test]
    fn the_fastest_running_transfer_leads_the_deck() {
        let running = |speed| TransferState::InProgress {
            bytes_per_sec: speed,
        };
        let transfers = map(vec![
            transfer(1, "a", Direction::Download, running(5)),
            transfer(2, "b", Direction::Upload, running(9)),
            transfer(3, "c", Direction::Download, TransferState::Paused),
            transfer(4, "d", Direction::Download, running(1)),
        ]);
        let (leader, others) = leading_transfer(&transfers).unwrap();
        assert_eq!(leader.id, TransferId(2));
        assert_eq!(others, 2);
        let idle = map(vec![transfer(
            1,
            "a",
            Direction::Download,
            TransferState::Paused,
        )]);
        assert!(leading_transfer(&idle).is_none());
    }

    #[test]
    fn sparklines_leave_headroom_above_a_steady_speed() {
        let close = |heights: Vec<f32>, expected: &[f32]| {
            assert_eq!(heights.len(), expected.len());
            for (height, want) in heights.iter().zip(expected) {
                assert!((height - want).abs() < 0.01, "{heights:?} vs {expected:?}");
            }
        };
        assert_eq!(sparkline(&[], 3), Vec::<f32>::new());
        close(sparkline(&[2_000_000; 5], 60), &[0.8; 5]);
        close(sparkline(&[0, 0, 0], 60), &[0.0; 3]);
        let spike = sparkline(&[100_000, 100_000, 100_000, 1_000_000], 60);
        assert!((spike[3] - 1.0).abs() < 0.01, "{spike:?}");
        assert!(spike[0] < 0.2, "{spike:?}");
        close(sparkline(&[9, 1_000_000, 1_000_000], 2), &[0.8, 0.8]);
        assert!(
            sparkline(&[10, 10], 60)[0] < 0.1,
            "a trickle stays near the floor"
        );
    }

    #[test]
    fn progress_is_a_fraction() {
        let mut t = transfer(1, "a", Direction::Download, TransferState::Connecting);
        assert!((progress(&t) - 0.25).abs() < f32::EPSILON);
        t.file.size = 0;
        t.bytes_done = 0;
        assert!(progress(&t).abs() < f32::EPSILON);
        t.state = TransferState::Completed;
        assert!((progress(&t) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn labels_and_tones_describe_state() {
        let cases = [
            (
                TransferState::Queued { place: Some(3) },
                "Queued (#3)",
                Tone::Warning,
            ),
            (
                TransferState::Queued { place: None },
                "Queued",
                Tone::Warning,
            ),
            (TransferState::Connecting, "Connecting", Tone::Normal),
            (
                TransferState::InProgress {
                    bytes_per_sec: 2048,
                },
                "2.0 KB/s",
                Tone::Active,
            ),
            (TransferState::Paused, "Paused", Tone::Normal),
            (TransferState::Completed, "Finished", Tone::Success),
            (
                TransferState::Failed {
                    reason: "Timed out".into(),
                },
                "Failed: Timed out",
                Tone::Danger,
            ),
        ];
        for (state, label, tone) in cases {
            assert_eq!(state_label(&state), label);
            assert_eq!(state_tone(&state), tone, "{label}");
        }
    }

    #[test]
    fn actions_depend_on_state() {
        let active = TransferState::InProgress { bytes_per_sec: 1 };
        let failed = TransferState::Failed {
            reason: String::new(),
        };
        assert!(can_pause(&active) && can_pause(&TransferState::Queued { place: None }));
        assert!(!can_pause(&TransferState::Paused) && !can_pause(&TransferState::Completed));
        assert!(can_resume(&TransferState::Paused) && !can_resume(&active));
        assert!(can_retry(&failed) && !can_retry(&TransferState::Completed));
    }
}
