//! Turning a user's flat list of shared folders into an expandable tree.

use std::collections::BTreeSet;

use slsk_proto::types::SharedFolder;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    /// The full backslash-separated path, used as the row's identity.
    pub path: String,
    pub name: String,
    pub depth: u16,
    pub has_children: bool,
    pub expanded: bool,
}

/// The rows to show, given which folder paths are expanded. Parent folders
/// that hold no files themselves are still listed, so the tree is complete.
pub fn folder_rows(folders: &[SharedFolder], expanded: &BTreeSet<String>) -> Vec<FolderRow> {
    let paths = all_paths(folders);
    let mut rows = Vec::new();
    for path in &paths {
        let parent = path.rsplit_once('\\').map(|(parent, _)| parent);
        let visible = parent.is_none_or(|parent| ancestors_expanded(parent, expanded));
        if !visible {
            continue;
        }
        let child_prefix = format!("{path}\\");
        rows.push(FolderRow {
            path: path.clone(),
            name: path.rsplit('\\').next().unwrap_or(path).to_owned(),
            depth: u16::try_from(path.matches('\\').count()).unwrap_or(u16::MAX),
            has_children: paths
                .range(child_prefix.clone()..)
                .next()
                .is_some_and(|next| next.starts_with(&child_prefix)),
            expanded: expanded.contains(path),
        });
    }
    rows
}

fn ancestors_expanded(path: &str, expanded: &BTreeSet<String>) -> bool {
    let mut current = Some(path);
    while let Some(folder) = current {
        if !expanded.contains(folder) {
            return false;
        }
        current = folder.rsplit_once('\\').map(|(parent, _)| parent);
    }
    true
}

/// Every folder path including implicit parents, for "expand all".
pub fn all_paths(folders: &[SharedFolder]) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    for folder in folders {
        let mut end = 0;
        for part in folder.path.split('\\') {
            end += part.len();
            paths.insert(folder.path[..end].to_owned());
            end += 1;
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str) -> SharedFolder {
        SharedFolder {
            path: path.into(),
            files: Vec::new(),
        }
    }

    fn shape(rows: &[FolderRow]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                let marker = match (row.has_children, row.expanded) {
                    (false, _) => " ",
                    (true, false) => "+",
                    (true, true) => "-",
                };
                format!(
                    "{}{marker}{}",
                    "  ".repeat(usize::from(row.depth)),
                    row.name
                )
            })
            .collect()
    }

    #[test]
    fn collapsed_tree_shows_only_roots() {
        let folders = [
            folder("Music\\Jazz"),
            folder("Music\\Rock\\Live"),
            folder("Books"),
        ];
        let rows = folder_rows(&folders, &BTreeSet::new());
        assert_eq!(shape(&rows), [" Books", "+Music"]);
    }

    #[test]
    fn expanding_shows_children_in_order() {
        let folders = [
            folder("Music\\Rock\\Live"),
            folder("Music\\Jazz"),
            folder("Books"),
        ];
        let expanded = BTreeSet::from(["Music".to_owned(), "Music\\Rock".to_owned()]);
        let rows = folder_rows(&folders, &expanded);
        assert_eq!(
            shape(&rows),
            [" Books", "-Music", "   Jazz", "  -Rock", "     Live"]
        );
        assert_eq!(rows[4].path, "Music\\Rock\\Live");
    }

    #[test]
    fn all_paths_include_parents() {
        let folders = [folder("a\\b\\c")];
        let paths: Vec<String> = all_paths(&folders).into_iter().collect();
        assert_eq!(paths, ["a", "a\\b", "a\\b\\c"]);
    }
}
