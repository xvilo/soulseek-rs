//! Total transfer speeds over the last minute, for the deck's speed trace.
//! Both front-ends call [`ThroughputHistory::record`] once a second.

use std::collections::{BTreeMap, VecDeque};

use crate::api::{Direction, Transfer, TransferId, TransferState};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Speeds {
    pub download: u64,
    pub upload: u64,
}

impl Speeds {
    /// The sum of every running transfer's speed, per direction.
    #[must_use]
    pub fn of(transfers: &BTreeMap<TransferId, Transfer>) -> Self {
        let mut speeds = Self::default();
        for transfer in transfers.values() {
            let TransferState::InProgress { bytes_per_sec } = transfer.state else {
                continue;
            };
            match transfer.direction {
                Direction::Download => speeds.download += bytes_per_sec,
                Direction::Upload => speeds.upload += bytes_per_sec,
            }
        }
        speeds
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThroughputHistory {
    samples: VecDeque<Speeds>,
}

impl Default for ThroughputHistory {
    fn default() -> Self {
        Self {
            samples: VecDeque::with_capacity(Self::SAMPLES),
        }
    }
}

impl ThroughputHistory {
    /// One sample a second for a minute.
    pub const SAMPLES: usize = 60;

    pub fn record(&mut self, speeds: Speeds) {
        if self.samples.len() == Self::SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(speeds);
    }

    /// Oldest first.
    pub fn samples(&self) -> impl ExactSizeIterator<Item = Speeds> + '_ {
        self.samples.iter().copied()
    }

    #[must_use]
    pub fn downloads(&self) -> Vec<u64> {
        self.samples.iter().map(|s| s.download).collect()
    }

    #[must_use]
    pub fn uploads(&self) -> Vec<u64> {
        self.samples.iter().map(|s| s.upload).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::api::{FileAttributes, RemoteFile};

    fn transfer(id: u64, direction: Direction, state: TransferState) -> (TransferId, Transfer) {
        let id = TransferId(id);
        let transfer = Transfer {
            id,
            direction,
            username: "bob".into(),
            file: RemoteFile {
                path: "a.mp3".into(),
                size: 100,
                attributes: FileAttributes::default(),
            },
            local_path: PathBuf::new(),
            bytes_done: 0,
            state,
        };
        (id, transfer)
    }

    #[test]
    fn speeds_add_up_running_transfers_per_direction() {
        let transfers = BTreeMap::from([
            transfer(
                1,
                Direction::Download,
                TransferState::InProgress { bytes_per_sec: 100 },
            ),
            transfer(
                2,
                Direction::Download,
                TransferState::InProgress { bytes_per_sec: 50 },
            ),
            transfer(
                3,
                Direction::Upload,
                TransferState::InProgress { bytes_per_sec: 7 },
            ),
            transfer(4, Direction::Download, TransferState::Paused),
        ]);
        assert_eq!(
            Speeds::of(&transfers),
            Speeds {
                download: 150,
                upload: 7
            }
        );
    }

    #[test]
    fn history_keeps_the_last_minute_oldest_first() {
        let mut history = ThroughputHistory::default();
        for second in 0..70 {
            history.record(Speeds {
                download: second,
                upload: 0,
            });
        }
        let downloads = history.downloads();
        assert_eq!(downloads.len(), ThroughputHistory::SAMPLES);
        assert_eq!(downloads.first(), Some(&10));
        assert_eq!(downloads.last(), Some(&69));
    }

    #[test]
    fn new_history_is_empty() {
        let history = ThroughputHistory::default();
        assert_eq!(history.samples().len(), 0);
        assert_eq!(history.uploads(), Vec::<u64>::new());
    }
}
