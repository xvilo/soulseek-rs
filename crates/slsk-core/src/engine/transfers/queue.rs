//! Which queued uploads start next. Users take turns, so one user with a
//! long queue can't hold every slot, and each user gets one upload at a
//! time.

use std::collections::BTreeSet;

use crate::api::TransferId;

/// An upload waiting for a slot, in the order it was queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Waiting<'a> {
    pub id: TransferId,
    pub username: &'a str,
}

/// Picks up to `free_slots` uploads. `busy_users` already have an upload
/// running; `last_served` is the user who got the previous slot, so the
/// turn passes to the next user after them.
pub(super) fn pick_uploads(
    waiting: &[Waiting<'_>],
    busy_users: &BTreeSet<&str>,
    free_slots: usize,
    last_served: Option<&str>,
) -> Vec<TransferId> {
    let mut busy = busy_users.clone();
    let mut last = last_served;
    let mut picked = Vec::new();
    while picked.len() < free_slots {
        let Some(next) = next_in_turn(waiting, &busy, last) else {
            break;
        };
        picked.push(next.id);
        busy.insert(next.username);
        last = Some(next.username);
    }
    picked
}

/// The oldest upload of the first free user after `last` in name order,
/// wrapping round to the start.
fn next_in_turn<'a>(
    waiting: &[Waiting<'a>],
    busy: &BTreeSet<&str>,
    last: Option<&str>,
) -> Option<Waiting<'a>> {
    let free_users: BTreeSet<&str> = waiting
        .iter()
        .map(|upload| upload.username)
        .filter(|username| !busy.contains(username))
        .collect();
    let user = last
        .and_then(|last| free_users.iter().find(|&&username| username > last))
        .or_else(|| free_users.first())?;
    waiting
        .iter()
        .find(|upload| upload.username == *user)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(list: &[(u64, &'static str)]) -> Vec<Waiting<'static>> {
        list.iter()
            .map(|&(id, username)| Waiting {
                id: TransferId(id),
                username,
            })
            .collect()
    }

    fn ids(picked: &[TransferId]) -> Vec<u64> {
        picked.iter().map(|id| id.0).collect()
    }

    #[test]
    fn users_take_turns_and_get_one_slot_each() {
        let queue = waiting(&[(1, "bob"), (2, "bob"), (3, "bob"), (4, "carol")]);
        let picked = pick_uploads(&queue, &BTreeSet::new(), 3, None);
        assert_eq!(ids(&picked), [1, 4]);
    }

    #[test]
    fn free_slots_limit_how_many_start() {
        let queue = waiting(&[(1, "bob"), (2, "carol"), (3, "dave")]);
        assert_eq!(ids(&pick_uploads(&queue, &BTreeSet::new(), 1, None)), [1]);
        let none = pick_uploads(&queue, &BTreeSet::new(), 0, None);
        assert_eq!(ids(&none), Vec::<u64>::new());
    }

    #[test]
    fn busy_users_wait() {
        let queue = waiting(&[(1, "bob"), (2, "carol")]);
        let busy = BTreeSet::from(["bob"]);
        assert_eq!(ids(&pick_uploads(&queue, &busy, 2, None)), [2]);
    }

    #[test]
    fn the_turn_passes_to_the_user_after_the_last_one_served() {
        let queue = waiting(&[(1, "bob"), (2, "carol"), (3, "dave")]);
        assert_eq!(
            ids(&pick_uploads(&queue, &BTreeSet::new(), 1, Some("bob"))),
            [2]
        );
        assert_eq!(
            ids(&pick_uploads(&queue, &BTreeSet::new(), 1, Some("dave"))),
            [1]
        );
        assert_eq!(
            ids(&pick_uploads(&queue, &BTreeSet::new(), 3, Some("carol"))),
            [3, 1, 2]
        );
    }
}
