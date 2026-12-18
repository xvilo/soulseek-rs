use std::collections::HashSet;
use std::path::{Path, PathBuf};

const FALLBACK_NAME: &str = "Share";

/// Gives each shared folder the name peers see it under: the folder's own
/// name, with " (2)", " (3)" and so on added when two folders share a name.
///
/// Names are assigned over the whole configured list in order, offline
/// folders included, so unplugging one share never renames another.
pub fn virtual_root_names(folders: &[PathBuf]) -> Vec<String> {
    let base_names: Vec<String> = folders.iter().map(|folder| base_name(folder)).collect();
    let real_names: HashSet<&str> = base_names.iter().map(String::as_str).collect();
    let mut taken = HashSet::new();
    let mut result = Vec::with_capacity(base_names.len());
    for base in &base_names {
        let mut candidate = base.clone();
        let mut number = 2;
        while taken.contains(&candidate)
            || (candidate != *base && real_names.contains(candidate.as_str()))
        {
            candidate = format!("{base} ({number})");
            number += 1;
        }
        taken.insert(candidate.clone());
        result.push(candidate);
    }
    result
}

fn base_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || FALLBACK_NAME.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folders: &[&str]) -> Vec<String> {
        let paths: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        virtual_root_names(&paths)
    }

    #[test]
    fn uses_the_folder_name() {
        assert_eq!(
            names(&["/Users/me/Music", "/data/Books"]),
            ["Music", "Books"]
        );
    }

    #[test]
    fn numbers_duplicates_in_order() {
        assert_eq!(
            names(&["/a/Music", "/b/Music", "/c/Music"]),
            ["Music", "Music (2)", "Music (3)"]
        );
    }

    #[test]
    fn generated_names_skip_real_folder_names() {
        assert_eq!(
            names(&["/a/Music", "/b/Music", "/c/Music (2)"]),
            ["Music", "Music (3)", "Music (2)"]
        );
    }

    #[test]
    fn folder_without_a_name_gets_a_fallback() {
        assert_eq!(names(&["/"]), ["Share"]);
    }
}
