//! Working out when `seekd` was offline from the times it was logged in.

use std::time::SystemTime;

use slsk_core::api::{Gap, GapReason};

/// A stretch of time `seekd` was logged in to the server, during one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPeriod {
    pub run: i64,
    pub from: SystemTime,
    pub to: SystemTime,
}

/// The gap between a logged-in period that ended at `from` and the next,
/// which started at `to`. A restart in between makes it one gap, counted as
/// `seekd` being down, rather than a restart and a disconnect back to back.
#[must_use]
pub fn gap_between(from: SystemTime, to: SystemTime, restarted: bool) -> Option<Gap> {
    (to > from).then_some(Gap {
        from,
        to,
        reason: if restarted {
            GapReason::DaemonDown
        } else {
            GapReason::ServerDisconnected
        },
    })
}

/// The gaps between `periods`, which are sorted by when they started.
#[must_use]
pub fn gaps_between(periods: &[LinkPeriod]) -> Vec<Gap> {
    periods
        .windows(2)
        .filter_map(|pair| gap_between(pair[0].to, pair[1].from, pair[0].run != pair[1].run))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn period(run: i64, from: u64, to: u64) -> LinkPeriod {
        LinkPeriod {
            run,
            from: at(from),
            to: at(to),
        }
    }

    #[test]
    fn a_restart_and_a_disconnect_are_told_apart() {
        let gaps = gaps_between(&[period(1, 0, 10), period(1, 15, 20), period(2, 40, 50)]);
        assert_eq!(
            gaps,
            [
                Gap {
                    from: at(10),
                    to: at(15),
                    reason: GapReason::ServerDisconnected
                },
                Gap {
                    from: at(20),
                    to: at(40),
                    reason: GapReason::DaemonDown
                },
            ]
        );
    }

    #[test]
    fn touching_or_overlapping_periods_leave_no_gap() {
        assert_eq!(
            gaps_between(&[period(1, 0, 10), period(1, 10, 20), period(2, 15, 30)]),
            []
        );
        assert_eq!(gaps_between(&[period(1, 0, 10)]), []);
        assert_eq!(gaps_between(&[]), []);
    }
}
