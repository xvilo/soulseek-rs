//! Turning a flat list of search results into the rows the table shows:
//! filtered, sorted, then grouped by user and folder.

use std::cmp::Ordering;
use std::collections::HashMap;

use slsk_core::api::SearchResult;

const MEBIBYTE: u64 = 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub min_bitrate: Option<u32>,
    pub min_size_mb: Option<u64>,
    pub max_size_mb: Option<u64>,
    /// Lowercase, without the dot.
    pub extensions: Vec<String>,
    pub free_slot_only: bool,
}

impl Filters {
    #[must_use]
    pub fn matches(&self, result: &SearchResult) -> bool {
        let file = &result.file;
        if let Some(min) = self.min_bitrate
            && file.attributes.bitrate.is_none_or(|bitrate| bitrate < min)
        {
            return false;
        }
        if self
            .min_size_mb
            .is_some_and(|min| file.size < min * MEBIBYTE)
        {
            return false;
        }
        if self
            .max_size_mb
            .is_some_and(|max| file.size > max * MEBIBYTE)
        {
            return false;
        }
        if !self.extensions.is_empty() {
            let extension = extension(file.file_name());
            if !self.extensions.contains(&extension) {
                return false;
            }
        }
        !self.free_slot_only || result.slot_free
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortKey {
    /// Free slot first, then shortest queue, then fastest.
    #[default]
    Best,
    FileName,
    Size,
    Bitrate,
    Speed,
    Queue,
    User,
}

impl SortKey {
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Best => Self::FileName,
            Self::FileName => Self::Size,
            Self::Size => Self::Bitrate,
            Self::Bitrate => Self::Speed,
            Self::Speed => Self::Queue,
            Self::Queue => Self::User,
            Self::User => Self::Best,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::FileName => "file name",
            Self::Size => "size",
            Self::Bitrate => "bitrate",
            Self::Speed => "speed",
            Self::Queue => "queue",
            Self::User => "user",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub reversed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A user's folder. `first` is the index of its first file in the
    /// results, which carries the user's slot, queue and speed.
    Folder {
        first: usize,
        file_count: usize,
        total_size: u64,
    },
    /// An index into the search tab's results.
    File(usize),
}

/// What a row stands for, independent of where it currently sits in the
/// table, so the selection can follow it when new results re-sort the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKey<'a> {
    Folder { username: &'a str, folder: &'a str },
    File(usize),
}

#[must_use]
pub fn row_key<'a>(row: &Row, results: &'a [SearchResult]) -> RowKey<'a> {
    match row {
        Row::Folder { first, .. } => RowKey::Folder {
            username: &results[*first].username,
            folder: results[*first].file.folder(),
        },
        Row::File(index) => RowKey::File(*index),
    }
}

/// One user's results: each folder's result indexes, in the order the
/// folders first appear.
struct UserGroup<'a> {
    folders: Vec<Vec<usize>>,
    folder_positions: HashMap<&'a str, usize>,
}

/// The order of groups follows the order of their best file under the
/// chosen sort, so sorting by bitrate puts the best-quality folders first.
#[must_use]
pub fn build_rows(results: &[SearchResult], filters: &Filters, sort: Sort) -> Vec<Row> {
    let mut indexes: Vec<usize> = (0..results.len())
        .filter(|&index| filters.matches(&results[index]))
        .collect();
    indexes.sort_by(|&a, &b| {
        let order = compare(&results[a], &results[b], sort.key);
        if sort.reversed {
            order.reverse()
        } else {
            order
        }
    });

    let mut users: Vec<UserGroup> = Vec::new();
    let mut user_positions: HashMap<&str, usize> = HashMap::new();
    for index in indexes {
        let result = &results[index];
        let user_position = *user_positions
            .entry(result.username.as_str())
            .or_insert_with(|| {
                users.push(UserGroup {
                    folders: Vec::new(),
                    folder_positions: HashMap::new(),
                });
                users.len() - 1
            });
        let user = &mut users[user_position];
        let path = result.file.folder();
        let folder_position = *user.folder_positions.entry(path).or_insert_with(|| {
            user.folders.push(Vec::new());
            user.folders.len() - 1
        });
        user.folders[folder_position].push(index);
    }

    let mut rows = Vec::new();
    for user in users {
        for files in user.folders {
            rows.push(Row::Folder {
                first: files[0],
                file_count: files.len(),
                total_size: files.iter().map(|&index| results[index].file.size).sum(),
            });
            rows.extend(files.into_iter().map(Row::File));
        }
    }
    rows
}

/// Lowercase text after the last dot of a file name, or "" without one.
#[must_use]
pub fn extension(file_name: &str) -> String {
    file_name
        .rsplit_once('.')
        .map_or_else(String::new, |(_, extension)| extension.to_lowercase())
}

fn compare(a: &SearchResult, b: &SearchResult, key: SortKey) -> Ordering {
    match key {
        SortKey::Best => b
            .slot_free
            .cmp(&a.slot_free)
            .then(a.queue_length.cmp(&b.queue_length))
            .then(b.avg_speed.cmp(&a.avg_speed)),
        SortKey::FileName => a
            .file
            .file_name()
            .to_lowercase()
            .cmp(&b.file.file_name().to_lowercase()),
        SortKey::Size => b.file.size.cmp(&a.file.size),
        SortKey::Bitrate => b.file.attributes.bitrate.cmp(&a.file.attributes.bitrate),
        SortKey::Speed => b.avg_speed.cmp(&a.avg_speed),
        SortKey::Queue => a.queue_length.cmp(&b.queue_length),
        SortKey::User => a.username.to_lowercase().cmp(&b.username.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use slsk_core::api::RemoteFile;
    use slsk_proto::types::FileAttributes;

    use super::*;

    fn result(user: &str, path: &str, size_mb: u64, bitrate: Option<u32>) -> SearchResult {
        SearchResult {
            username: user.into(),
            file: RemoteFile {
                path: path.into(),
                size: size_mb * MEBIBYTE,
                attributes: FileAttributes {
                    bitrate,
                    ..FileAttributes::default()
                },
            },
            slot_free: true,
            avg_speed: 100,
            queue_length: 0,
        }
    }

    fn files(rows: &[Row]) -> Vec<usize> {
        rows.iter()
            .filter_map(|row| match row {
                Row::File(index) => Some(*index),
                Row::Folder { .. } => None,
            })
            .collect()
    }

    #[test]
    fn min_bitrate_drops_lower_and_unknown_bitrates() {
        let filters = Filters {
            min_bitrate: Some(256),
            ..Filters::default()
        };
        assert!(filters.matches(&result("a", "x\\a.mp3", 5, Some(320))));
        assert!(!filters.matches(&result("a", "x\\a.mp3", 5, Some(128))));
        assert!(!filters.matches(&result("a", "x\\a.mp3", 5, None)));
    }

    #[test]
    fn size_bounds_are_in_mebibytes_and_inclusive() {
        let filters = Filters {
            min_size_mb: Some(2),
            max_size_mb: Some(10),
            ..Filters::default()
        };
        assert!(filters.matches(&result("a", "x\\a.mp3", 2, None)));
        assert!(filters.matches(&result("a", "x\\a.mp3", 10, None)));
        assert!(!filters.matches(&result("a", "x\\a.mp3", 1, None)));
        assert!(!filters.matches(&result("a", "x\\a.mp3", 11, None)));
    }

    #[test]
    fn extension_filter_ignores_case() {
        let filters = Filters {
            extensions: vec!["flac".into(), "wav".into()],
            ..Filters::default()
        };
        assert!(filters.matches(&result("a", "x\\a.FLAC", 5, None)));
        assert!(filters.matches(&result("a", "x\\a.wav", 5, None)));
        assert!(!filters.matches(&result("a", "x\\a.mp3", 5, None)));
        assert!(!filters.matches(&result("a", "x\\flac", 5, None)));
    }

    #[test]
    fn free_slot_only_drops_busy_users() {
        let filters = Filters {
            free_slot_only: true,
            ..Filters::default()
        };
        let mut busy = result("a", "x\\a.mp3", 5, None);
        busy.slot_free = false;
        assert!(!filters.matches(&busy));
        assert!(filters.matches(&result("a", "x\\a.mp3", 5, None)));
    }

    #[test]
    fn rows_group_by_user_then_folder() {
        let results = vec![
            result("bob", "Music\\A\\1.mp3", 5, None),
            result("amy", "Music\\B\\1.mp3", 5, None),
            result("bob", "Music\\C\\1.mp3", 5, None),
            result("bob", "Music\\A\\2.mp3", 5, None),
        ];
        let rows = build_rows(&results, &Filters::default(), Sort::default());
        assert_eq!(
            rows,
            vec![
                Row::Folder {
                    first: 0,
                    file_count: 2,
                    total_size: 10 * MEBIBYTE
                },
                Row::File(0),
                Row::File(3),
                Row::Folder {
                    first: 2,
                    file_count: 1,
                    total_size: 5 * MEBIBYTE
                },
                Row::File(2),
                Row::Folder {
                    first: 1,
                    file_count: 1,
                    total_size: 5 * MEBIBYTE
                },
                Row::File(1),
            ]
        );
    }

    #[test]
    fn best_sort_prefers_free_slots_then_short_queues_then_speed() {
        let mut busy = result("busy", "x\\1.mp3", 5, None);
        busy.slot_free = false;
        let mut queued = result("queued", "x\\1.mp3", 5, None);
        queued.queue_length = 4;
        let mut fast = result("fast", "x\\1.mp3", 5, None);
        fast.avg_speed = 9000;
        let results = vec![busy, queued, result("slow", "x\\1.mp3", 5, None), fast];
        let rows = build_rows(&results, &Filters::default(), Sort::default());
        assert_eq!(files(&rows), vec![3, 2, 1, 0]);
    }

    #[test]
    fn bitrate_sort_is_descending_and_can_be_reversed() {
        let results = vec![
            result("a", "x\\1.mp3", 5, Some(128)),
            result("b", "x\\1.mp3", 5, Some(320)),
            result("c", "x\\1.mp3", 5, None),
        ];
        let sort = Sort {
            key: SortKey::Bitrate,
            reversed: false,
        };
        assert_eq!(
            files(&build_rows(&results, &Filters::default(), sort)),
            vec![1, 0, 2]
        );
        let reversed = Sort {
            reversed: true,
            ..sort
        };
        assert_eq!(
            files(&build_rows(&results, &Filters::default(), reversed)),
            vec![2, 0, 1]
        );
    }

    #[test]
    fn name_and_user_sorts_are_alphabetical_ignoring_case() {
        let results = vec![
            result("Zed", "x\\b.mp3", 5, None),
            result("amy", "y\\C.mp3", 5, None),
            result("bo", "z\\a.mp3", 5, None),
        ];
        let by_name = Sort {
            key: SortKey::FileName,
            reversed: false,
        };
        assert_eq!(
            files(&build_rows(&results, &Filters::default(), by_name)),
            vec![2, 0, 1]
        );
        let by_user = Sort {
            key: SortKey::User,
            reversed: false,
        };
        assert_eq!(
            files(&build_rows(&results, &Filters::default(), by_user)),
            vec![1, 2, 0]
        );
    }

    #[test]
    fn filtered_out_files_leave_no_empty_folders() {
        let results = vec![
            result("a", "x\\1.mp3", 5, Some(128)),
            result("b", "y\\1.mp3", 5, Some(320)),
        ];
        let filters = Filters {
            min_bitrate: Some(256),
            ..Filters::default()
        };
        let rows = build_rows(&results, &filters, Sort::default());
        assert_eq!(rows.len(), 2);
        assert_eq!(files(&rows), vec![1]);
    }
}
