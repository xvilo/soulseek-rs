use std::collections::BTreeSet;

use slsk_proto::types::FileEntry;

use super::ShareIndex;
use crate::query::Query;

impl ShareIndex {
    /// Answers a search the way Soulseek clients do. Returns nothing for
    /// queries containing one of `excluded_phrases`, and at most
    /// `max_results` files.
    #[must_use]
    pub fn search(
        &self,
        query: &str,
        excluded_phrases: &[String],
        max_results: usize,
    ) -> Vec<FileEntry> {
        if contains_excluded_phrase(query, excluded_phrases) {
            return Vec::new();
        }
        let query = Query::parse(query);
        if !query.has_positive_terms() {
            return Vec::new();
        }
        let mut matches = self.files_with_all_terms(&query);
        for word in &query.excluded {
            if let Some(ids) = self.words.get(word) {
                matches.retain(|id| ids.binary_search(id).is_err());
            }
        }
        matches
            .into_iter()
            .take(max_results)
            .map(|id| self.entry(id, &self.files[id].virtual_path))
            .collect()
    }

    fn files_with_all_terms(&self, query: &Query) -> Vec<usize> {
        let mut required = Vec::new();
        for word in &query.required {
            match self.words.get(word) {
                Some(ids) => required.push(ids.as_slice()),
                None => return Vec::new(),
            }
        }
        let suffix_matches: Vec<Vec<usize>> = query
            .suffixes
            .iter()
            .map(|suffix| self.files_with_word_ending(suffix))
            .collect();
        let mut lists: Vec<&[usize]> = required;
        lists.extend(suffix_matches.iter().map(Vec::as_slice));
        lists.sort_by_key(|ids| ids.len());
        let Some((shortest, others)) = lists.split_first() else {
            return Vec::new();
        };
        let mut matches = shortest.to_vec();
        for ids in others {
            matches.retain(|id| ids.binary_search(id).is_ok());
        }
        matches
    }

    fn files_with_word_ending(&self, suffix: &str) -> Vec<usize> {
        let ids: BTreeSet<usize> = self
            .words
            .iter()
            .filter(|(word, _)| word.ends_with(suffix))
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        ids.into_iter().collect()
    }
}

fn contains_excluded_phrase(query: &str, excluded_phrases: &[String]) -> bool {
    let query = query.to_lowercase();
    excluded_phrases
        .iter()
        .map(|phrase| phrase.trim().to_lowercase())
        .any(|phrase| !phrase.is_empty() && query.contains(&phrase))
}
