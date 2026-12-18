/// Splits text into lowercase words, breaking on anything that isn't a letter or digit.
pub fn split_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_punctuation_and_backslashes() {
        assert_eq!(
            split_words("Music\\Daft Punk\\01 - One_More-Time.flac"),
            ["music", "daft", "punk", "01", "one", "more", "time", "flac"]
        );
    }

    #[test]
    fn lowercases_unicode() {
        assert_eq!(
            split_words("Ólafur ARNALDS – Ljósið"),
            ["ólafur", "arnalds", "ljósið"]
        );
    }
}
