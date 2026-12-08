use unicode_segmentation::UnicodeSegmentation;

/// Counts words the way writers expect: runs of letters and digits, with
/// apostrophes and hyphens inside a word kept as part of it.
pub fn count_words(text: &str) -> usize {
    text.unicode_words().count()
}

/// Byte offset of the start of the word before `offset` (for Option+Left).
pub fn previous_word_boundary(text: &str, offset: usize) -> usize {
    let mut last = 0;
    for (ix, word) in text.split_word_bound_indices() {
        if ix >= offset {
            break;
        }
        if word.chars().any(|c| c.is_alphanumeric()) {
            last = ix;
        }
    }
    last
}

/// Byte offset of the end of the word after `offset` (for Option+Right).
pub fn next_word_boundary(text: &str, offset: usize) -> usize {
    for (ix, word) in text.split_word_bound_indices() {
        let end = ix + word.len();
        if end <= offset {
            continue;
        }
        if word.chars().any(|c| c.is_alphanumeric()) {
            return end;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_words() {
        assert_eq!(count_words("Curiosity rarely begins with ignorance."), 5);
        assert_eq!(count_words("don't half-finished"), 3);
        assert_eq!(count_words("   "), 0);
    }

    #[test]
    fn word_boundaries() {
        let t = "one two  three";
        assert_eq!(previous_word_boundary(t, 7), 4);
        assert_eq!(previous_word_boundary(t, 4), 0);
        assert_eq!(next_word_boundary(t, 0), 3);
        assert_eq!(next_word_boundary(t, 3), 7);
        assert_eq!(next_word_boundary(t, 9), 14);
    }
}
