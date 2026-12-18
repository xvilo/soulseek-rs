use crate::words::split_words;

/// A search query split the way Soulseek clients read it: plain words must
/// all appear, `*word` matches any path word ending in `word`, and `-word`
/// excludes results containing it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub required: Vec<String>,
    pub suffixes: Vec<String>,
    pub excluded: Vec<String>,
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut query = Self::default();
        for term in text.split_whitespace() {
            if let Some(rest) = term.strip_prefix('-') {
                query.excluded.extend(split_words(rest));
            } else if let Some(rest) = term.strip_prefix('*') {
                query.suffixes.extend(split_words(rest));
            } else {
                query.required.extend(split_words(term));
            }
        }
        query
    }

    /// A query with only exclusions would match almost everything we share.
    pub fn has_positive_terms(&self) -> bool {
        !self.required.is_empty() || !self.suffixes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_string()).collect()
    }

    #[test]
    fn plain_terms_are_required_and_lowercased() {
        let query = Query::parse("Daft PUNK");
        assert_eq!(query.required, words(&["daft", "punk"]));
        assert_eq!(query.suffixes, words(&[]));
        assert_eq!(query.excluded, words(&[]));
    }

    #[test]
    fn prefixes_are_read_before_splitting() {
        let query = Query::parse("daft-punk -live *ork");
        assert_eq!(query.required, words(&["daft", "punk"]));
        assert_eq!(query.excluded, words(&["live"]));
        assert_eq!(query.suffixes, words(&["ork"]));
    }

    #[test]
    fn bare_prefix_characters_are_ignored() {
        let query = Query::parse("- * beatles");
        assert_eq!(
            query,
            Query {
                required: words(&["beatles"]),
                ..Query::default()
            }
        );
    }

    #[test]
    fn exclusions_alone_are_not_positive() {
        assert!(!Query::parse("-live -remix").has_positive_terms());
        assert!(!Query::parse("   ").has_positive_terms());
        assert!(Query::parse("*mix").has_positive_terms());
        assert!(Query::parse("abba").has_positive_terms());
    }
}
