//! `SHA256SUMS` as written by `sha256sum`: one `<hex>  <name>` per line.

use std::collections::HashMap;
use std::fmt::Write;

use sha2::{Digest, Sha256};

#[must_use]
pub fn parse(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (digest, name) = line.split_once(' ')?;
            // Binary mode marks the name with a `*` instead of a space.
            let name = name.strip_prefix([' ', '*'])?;
            let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| (name.to_owned(), digest.to_ascii_lowercase()))
        })
        .collect()
}

#[must_use]
pub fn hex_digest(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[must_use]
pub fn matches(expected: &str, actual: &str) -> bool {
    !expected.is_empty() && expected.eq_ignore_ascii_case(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &str = "\
1111111111111111111111111111111111111111111111111111111111111111  seek-tui-0.3.0-linux-x86_64.tar.gz
2222222222222222222222222222222222222222222222222222222222222222 *seek-gui-0.3.0-windows-x86_64.zip

not a line
";

    #[test]
    fn sha256sum_output_parses_in_text_and_binary_mode() {
        let sums = parse(SUMS);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums["seek-tui-0.3.0-linux-x86_64.tar.gz"], "1".repeat(64));
        assert_eq!(sums["seek-gui-0.3.0-windows-x86_64.zip"], "2".repeat(64));
    }

    #[test]
    fn digests_compare_without_regard_to_case_and_reject_a_mismatch() {
        let digest = hex_digest(Sha256::new_with_prefix(b"seek"));
        assert!(matches(&digest.to_uppercase(), &digest));
        assert!(!matches(&"0".repeat(64), &digest));
        assert!(!matches("", &digest));
    }
}
