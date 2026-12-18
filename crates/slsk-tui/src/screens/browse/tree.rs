//! A user's shared folders as an expandable tree. Peers send a flat list of
//! folder paths, and parents that hold no files are often missing from it,
//! so every path prefix becomes a node.

use std::collections::HashSet;
use std::hash::BuildHasher;

use slsk_proto::types::SharedFolder;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    /// The full backslash-separated path, as the peer knows it.
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub has_children: bool,
}

/// Every folder in depth-first order, siblings sorted ignoring case.
#[must_use]
pub fn folder_tree(folders: &[SharedFolder]) -> Vec<TreeNode> {
    let mut paths: HashSet<&str> = HashSet::new();
    for folder in folders {
        let mut path = folder.path.as_str();
        loop {
            paths.insert(path);
            match parent(path) {
                Some(up) => path = up,
                None => break,
            }
        }
    }
    let mut sorted: Vec<&str> = paths.into_iter().collect();
    sorted.sort_by_cached_key(|path| {
        path.split('\\')
            .map(str::to_lowercase)
            .collect::<Vec<String>>()
    });
    let mut nodes: Vec<TreeNode> = sorted
        .iter()
        .map(|path| TreeNode {
            path: (*path).to_owned(),
            name: path.rsplit('\\').next().unwrap_or(path).to_owned(),
            depth: path.matches('\\').count(),
            has_children: false,
        })
        .collect();
    for index in 1..nodes.len() {
        if nodes[index].depth > nodes[index - 1].depth {
            nodes[index - 1].has_children = true;
        }
    }
    nodes
}

/// The nodes whose ancestors are all expanded.
#[must_use]
pub fn visible<'a, S: BuildHasher>(
    nodes: &'a [TreeNode],
    expanded: &HashSet<String, S>,
) -> Vec<&'a TreeNode> {
    nodes
        .iter()
        .filter(|node| {
            let mut path = node.path.as_str();
            while let Some(up) = parent(path) {
                if !expanded.contains(up) {
                    return false;
                }
                path = up;
            }
            true
        })
        .collect()
}

/// The path of the folder that contains `path`, if any.
#[must_use]
pub fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('\\').map(|(parent, _)| parent)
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

    fn paths(nodes: &[&TreeNode]) -> Vec<String> {
        nodes.iter().map(|node| node.path.clone()).collect()
    }

    #[test]
    fn missing_parents_are_added_and_order_is_depth_first() {
        let nodes = folder_tree(&[
            folder("Music\\b\\inner"),
            folder("Music\\A"),
            folder("Books"),
        ]);
        let listed: Vec<(&str, &str, usize, bool)> = nodes
            .iter()
            .map(|node| {
                (
                    node.path.as_str(),
                    node.name.as_str(),
                    node.depth,
                    node.has_children,
                )
            })
            .collect();
        assert_eq!(
            listed,
            vec![
                ("Books", "Books", 0, false),
                ("Music", "Music", 0, true),
                ("Music\\A", "A", 1, false),
                ("Music\\b", "b", 1, true),
                ("Music\\b\\inner", "inner", 2, false),
            ]
        );
    }

    #[test]
    fn collapsed_folders_hide_their_descendants() {
        let nodes = folder_tree(&[folder("Music\\b\\inner"), folder("Music\\A")]);
        let mut expanded = HashSet::new();
        assert_eq!(paths(&visible(&nodes, &expanded)), vec!["Music"]);
        expanded.insert("Music".to_owned());
        assert_eq!(
            paths(&visible(&nodes, &expanded)),
            vec!["Music", "Music\\A", "Music\\b"]
        );
        expanded.insert("Music\\b".to_owned());
        assert_eq!(visible(&nodes, &expanded).len(), 4);
        expanded.remove("Music");
        assert_eq!(paths(&visible(&nodes, &expanded)), vec!["Music"]);
    }

    #[test]
    fn parent_strips_the_last_component() {
        assert_eq!(parent("a\\b\\c"), Some("a\\b"));
        assert_eq!(parent("a"), None);
    }
}
