//! macOS services through AppKit.

use std::ops::Range;

use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};

use crate::{SpellChecker, utf16_to_utf8_range};

/// The system spellchecker, using the user's language settings and dictionary.
#[derive(Debug, Default)]
pub struct MacSpellChecker;

impl MacSpellChecker {
    pub fn new() -> Self {
        Self
    }
}

impl SpellChecker for MacSpellChecker {
    fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        let checker = NSSpellChecker::sharedSpellChecker();
        let ns = NSString::from_str(text);
        let total = text.encode_utf16().count();
        let mut out = Vec::new();
        let mut offset = 0usize;
        while offset < total {
            let found: NSRange = checker.checkSpellingOfString_startingAt(&ns, offset as isize);
            // NSNotFound (or an empty range) means no more misspellings; a
            // location before `offset` means the search wrapped around.
            if found.length == 0 || found.location >= total || found.location < offset {
                break;
            }
            let utf16 = found.location..found.location + found.length;
            out.push(utf16_to_utf8_range(text, utf16.clone()));
            offset = utf16.end;
        }
        out
    }

    fn suggestions(&self, word: &str) -> Vec<String> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let ns = NSString::from_str(word);
        let range = NSRange::new(0, word.encode_utf16().count());
        checker
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &ns, None, 0)
            .map(|guesses| guesses.iter().map(|g| g.to_string()).collect())
            .unwrap_or_default()
    }

    fn learn(&self, word: &str) {
        let checker = NSSpellChecker::sharedSpellChecker();
        checker.learnWord(&NSString::from_str(word));
    }
}
