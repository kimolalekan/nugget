//! In-memory implementations for tests.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Mutex;

use crate::{SecretError, SecretStore, SpellChecker};

/// Flags any word (letters only) that is not in its word list.
#[derive(Debug, Default)]
pub struct WordListSpellChecker {
    words: Mutex<HashSet<String>>,
}

impl WordListSpellChecker {
    pub fn new<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            words: Mutex::new(words.into_iter().map(|w| w.to_lowercase()).collect()),
        }
    }
}

impl SpellChecker for WordListSpellChecker {
    fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        let words = self.words.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        let mut start = None;
        for (ix, ch) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ' ')))
        {
            match (ch.is_alphabetic() || ch == '\'', start) {
                (true, None) => start = Some(ix),
                (false, Some(s)) => {
                    if !words.contains(&text[s..ix].to_lowercase()) {
                        out.push(s..ix);
                    }
                    start = None;
                }
                _ => {}
            }
        }
        out
    }

    fn suggestions(&self, word: &str) -> Vec<String> {
        let words = self.words.lock().unwrap_or_else(|e| e.into_inner());
        let mut close: Vec<_> = words
            .iter()
            .filter(|w| {
                w.len().abs_diff(word.len()) <= 1 && w.chars().next() == word.chars().next()
            })
            .cloned()
            .collect();
        close.sort();
        close
    }

    fn learn(&self, word: &str) {
        self.words
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(word.to_lowercase());
    }
}

#[derive(Debug, Default)]
pub struct MemorySecretStore {
    values: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> Result<String, SecretError> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
            .ok_or_else(|| SecretError::NotFound(name.to_string()))
    }
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), SecretError> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_unknown_words() {
        let checker = WordListSpellChecker::new(["the", "curious", "mind"]);
        let text = "the curiuos mind";
        let bad = checker.misspelled(text);
        assert_eq!(bad.len(), 1);
        assert_eq!(&text[bad[0].clone()], "curiuos");
        checker.learn("curiuos");
        assert!(checker.misspelled(text).is_empty());
    }
}
