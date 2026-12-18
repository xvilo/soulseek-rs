//! Filtering, sorting and grouping search results into the rows the results
//! list draws: one row per user, per folder, and per file.

use slsk_core::api::SearchResult;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub min_bitrate: Option<u32>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Lowercase, without the dot. Empty means any extension.
    pub extensions: Vec<String>,
    pub free_slot_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    File,
    Size,
    Quality,
    User,
    FreeSlot,
    Queue,
    Speed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Speed,
            descending: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultRow {
    User {
        username: String,
        file_count: usize,
        slot_free: bool,
        avg_speed: u32,
        queue_length: u32,
    },
    Folder {
        username: String,
        folder: String,
        file_count: usize,
    },
    /// An index into the search tab's results.
    File(usize),
}

pub const MEGABYTE: u64 = 1024 * 1024;

/// Builds filters from the filter bar's text boxes. Sizes are typed in
/// megabytes; text that isn't a number leaves that filter off.
pub fn filters_from_text(
    min_bitrate: &str,
    min_mb: &str,
    max_mb: &str,
    extensions: &str,
) -> SearchFilters {
    let megabytes = |text: &str| text.trim().parse::<u64>().ok().map(|mb| mb * MEGABYTE);
    SearchFilters {
        min_bitrate: min_bitrate.trim().parse().ok(),
        min_size: megabytes(min_mb),
        max_size: megabytes(max_mb),
        extensions: parse_extensions(extensions),
        free_slot_only: false,
    }
}

/// Splits text like "flac, .MP3 ogg" into `["flac", "mp3", "ogg"]`.
pub fn parse_extensions(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .map(|part| part.trim_start_matches('.').to_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map_or_default(|(_, extension)| extension.to_lowercase())
}

fn is_lossless(result: &SearchResult) -> bool {
    let attributes = &result.file.attributes;
    attributes.sample_rate.is_some() || attributes.bit_depth.is_some()
}

/// Lossless files rarely report a bitrate, so theirs is estimated from the
/// sample rate and bit depth of a stereo stream.
fn effective_bitrate(result: &SearchResult) -> u32 {
    let attributes = &result.file.attributes;
    attributes.bitrate.unwrap_or_else(|| {
        let sample_rate = attributes.sample_rate.unwrap_or(0);
        let bit_depth = attributes.bit_depth.unwrap_or(16);
        sample_rate.saturating_mul(bit_depth).saturating_mul(2) / 1000
    })
}

impl SearchFilters {
    pub fn matches(&self, result: &SearchResult) -> bool {
        if self.free_slot_only && !result.slot_free {
            return false;
        }
        let size = result.file.size;
        if self.min_size.is_some_and(|min| size < min)
            || self.max_size.is_some_and(|max| size > max)
        {
            return false;
        }
        if let Some(min_bitrate) = self.min_bitrate {
            let passes = match result.file.attributes.bitrate {
                Some(bitrate) => bitrate >= min_bitrate,
                None => is_lossless(result),
            };
            if !passes {
                return false;
            }
        }
        self.extensions.is_empty() || self.extensions.contains(&extension(&result.file.path))
    }

    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

fn compare(a: &SearchResult, b: &SearchResult, key: SortKey) -> std::cmp::Ordering {
    match key {
        SortKey::File => a
            .file
            .file_name()
            .to_lowercase()
            .cmp(&b.file.file_name().to_lowercase()),
        SortKey::Size => a.file.size.cmp(&b.file.size),
        SortKey::Quality => effective_bitrate(a).cmp(&effective_bitrate(b)),
        SortKey::User => a.username.to_lowercase().cmp(&b.username.to_lowercase()),
        SortKey::FreeSlot => a.slot_free.cmp(&b.slot_free),
        SortKey::Queue => a.queue_length.cmp(&b.queue_length),
        SortKey::Speed => a.avg_speed.cmp(&b.avg_speed),
    }
}

struct UserGroup<'a> {
    first: &'a SearchResult,
    folders: Vec<(&'a str, Vec<usize>)>,
}

/// Users and folders appear in the order of their first file after sorting,
/// so the groups follow the chosen column too.
pub fn result_rows(
    results: &[SearchResult],
    filters: &SearchFilters,
    sort: Sort,
) -> Vec<ResultRow> {
    let mut order: Vec<usize> = (0..results.len())
        .filter(|&index| filters.matches(&results[index]))
        .collect();
    order.sort_by(|&a, &b| {
        let ordering = compare(&results[a], &results[b], sort.key);
        if sort.descending {
            ordering.reverse()
        } else {
            ordering
        }
    });

    let mut groups: Vec<UserGroup> = Vec::new();
    let mut group_of_user = std::collections::HashMap::new();
    for index in order {
        let result = &results[index];
        let group_index = *group_of_user
            .entry(result.username.as_str())
            .or_insert_with(|| {
                groups.push(UserGroup {
                    first: result,
                    folders: Vec::new(),
                });
                groups.len() - 1
            });
        let folders = &mut groups[group_index].folders;
        let folder = result.file.folder();
        match folders.iter_mut().find(|(name, _)| *name == folder) {
            Some((_, files)) => files.push(index),
            None => folders.push((folder, vec![index])),
        }
    }

    let mut rows = Vec::new();
    for group in groups {
        rows.push(ResultRow::User {
            username: group.first.username.clone(),
            file_count: group.folders.iter().map(|(_, files)| files.len()).sum(),
            slot_free: group.first.slot_free,
            avg_speed: group.first.avg_speed,
            queue_length: group.first.queue_length,
        });
        for (folder, files) in group.folders {
            rows.push(ResultRow::Folder {
                username: group.first.username.clone(),
                folder: folder.to_owned(),
                file_count: files.len(),
            });
            rows.extend(files.into_iter().map(ResultRow::File));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use slsk_core::api::RemoteFile;
    use slsk_proto::types::FileAttributes;

    use super::*;

    fn result(user: &str, path: &str, size: u64, bitrate: Option<u32>) -> SearchResult {
        SearchResult {
            username: user.into(),
            file: RemoteFile {
                path: path.into(),
                size,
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

    #[test]
    fn filters_are_read_from_text_boxes() {
        let filters = filters_from_text("256", " 2 ", "abc", "flac");
        assert_eq!(
            filters,
            SearchFilters {
                min_bitrate: Some(256),
                min_size: Some(2 * MEGABYTE),
                max_size: None,
                extensions: vec!["flac".into()],
                free_slot_only: false,
            }
        );
        assert!(filters_from_text("", "", "", "").is_empty());
    }

    #[test]
    fn extensions_are_normalised() {
        assert_eq!(
            parse_extensions(" flac, .MP3  ogg,"),
            ["flac", "mp3", "ogg"]
        );
        assert_eq!(parse_extensions("  "), Vec::<String>::new());
    }

    #[test]
    fn filters_check_bitrate_size_extension_and_slot() {
        let mp3 = result("a", "Music\\song.mp3", 5_000, Some(192));
        let filters = SearchFilters {
            min_bitrate: Some(256),
            ..SearchFilters::default()
        };
        assert!(!filters.matches(&mp3));

        let filters = SearchFilters {
            min_size: Some(6_000),
            ..SearchFilters::default()
        };
        assert!(!filters.matches(&mp3));
        let filters = SearchFilters {
            max_size: Some(4_000),
            ..SearchFilters::default()
        };
        assert!(!filters.matches(&mp3));

        let filters = SearchFilters {
            extensions: vec!["flac".into()],
            ..SearchFilters::default()
        };
        assert!(!filters.matches(&mp3));
        let filters = SearchFilters {
            extensions: vec!["mp3".into()],
            ..SearchFilters::default()
        };
        assert!(filters.matches(&mp3));

        let busy = SearchResult {
            slot_free: false,
            ..mp3.clone()
        };
        let filters = SearchFilters {
            free_slot_only: true,
            ..SearchFilters::default()
        };
        assert!(!filters.matches(&busy));
        assert!(filters.matches(&mp3));
    }

    #[test]
    fn lossless_files_without_bitrate_pass_the_bitrate_filter() {
        let mut flac = result("a", "Music\\song.flac", 1, None);
        flac.file.attributes.sample_rate = Some(44_100);
        let unknown = result("a", "Music\\notes.txt", 1, None);
        let filters = SearchFilters {
            min_bitrate: Some(320),
            ..SearchFilters::default()
        };
        assert!(filters.matches(&flac));
        assert!(!filters.matches(&unknown));
    }

    #[test]
    fn rows_group_by_user_then_folder() {
        let results = vec![
            result("bob", "Music\\A\\1.mp3", 1, None),
            result("amy", "Share\\X\\1.mp3", 1, None),
            result("bob", "Music\\B\\2.mp3", 1, None),
            result("bob", "Music\\A\\3.mp3", 1, None),
        ];
        let sort = Sort {
            key: SortKey::File,
            descending: false,
        };
        let rows = result_rows(&results, &SearchFilters::default(), sort);
        let summary: Vec<String> = rows
            .iter()
            .map(|row| match row {
                ResultRow::User {
                    username,
                    file_count,
                    ..
                } => format!("user {username} {file_count}"),
                ResultRow::Folder {
                    folder, file_count, ..
                } => format!("folder {folder} {file_count}"),
                ResultRow::File(index) => format!("file {index}"),
            })
            .collect();
        assert_eq!(
            summary,
            [
                "user bob 3",
                "folder Music\\A 2",
                "file 0",
                "file 3",
                "folder Music\\B 1",
                "file 2",
                "user amy 1",
                "folder Share\\X 1",
                "file 1",
            ]
        );
    }

    #[test]
    fn sorting_orders_files_and_groups() {
        let results = vec![
            result("small", "M\\a.mp3", 10, None),
            result("big", "M\\b.mp3", 30, None),
            result("small", "M\\c.mp3", 20, None),
        ];
        let sort = Sort {
            key: SortKey::Size,
            descending: true,
        };
        let rows = result_rows(&results, &SearchFilters::default(), sort);
        let files: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                ResultRow::File(index) => Some(*index),
                _ => None,
            })
            .collect();
        assert_eq!(files, [1, 2, 0]);
        assert!(matches!(&rows[0], ResultRow::User { username, .. } if username == "big"));
    }

    #[test]
    fn filtered_out_files_leave_no_empty_groups() {
        let results = vec![result("bob", "M\\a.mp3", 10, None)];
        let filters = SearchFilters {
            min_size: Some(100),
            ..SearchFilters::default()
        };
        assert_eq!(result_rows(&results, &filters, Sort::default()), []);
    }
}
