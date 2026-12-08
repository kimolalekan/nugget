//! The book-wide spelling convention. Proofreading follows it so it never
//! swaps "colour" and "color" back and forth.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spelling {
    #[default]
    Us,
    Uk,
}

impl Spelling {
    pub const ALL: [Spelling; 2] = [Spelling::Us, Spelling::Uk];

    pub fn label(self) -> &'static str {
        match self {
            Spelling::Us => "US",
            Spelling::Uk => "UK",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Spelling::Us => "color, organize, center",
            Spelling::Uk => "colour, organise, centre",
        }
    }

    /// Reads the convention from a locale such as `en_GB.UTF-8`.
    pub fn from_locale(locale: &str) -> Self {
        let normalized = locale.trim().to_ascii_lowercase().replace('-', "_");
        let mut parts = normalized.split(['_', '.']);
        let language = parts.next().unwrap_or_default();
        let region = parts.next().unwrap_or_default();
        if language == "en" && matches!(region, "gb" | "uk" | "au" | "nz" | "ie" | "za") {
            Spelling::Uk
        } else {
            Spelling::Us
        }
    }

    /// The system locale's convention, defaulting to US when it is unset.
    pub fn from_system() -> Self {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    return Self::from_locale(&value);
                }
            }
        }
        Spelling::Us
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_british_and_american_locales() {
        assert_eq!(Spelling::from_locale("en_GB.UTF-8"), Spelling::Uk);
        assert_eq!(Spelling::from_locale("en-GB"), Spelling::Uk);
        assert_eq!(Spelling::from_locale("en_AU.UTF-8"), Spelling::Uk);
        assert_eq!(Spelling::from_locale("en_US.UTF-8"), Spelling::Us);
        assert_eq!(Spelling::from_locale("en-US"), Spelling::Us);
        assert_eq!(Spelling::from_locale("C"), Spelling::Us);
        assert_eq!(Spelling::from_locale(""), Spelling::Us);
    }

    #[test]
    fn serialises_as_a_lowercase_word() {
        let uk = serde_json::to_string(&Spelling::Uk).unwrap();
        assert_eq!(uk, "\"uk\"");
        assert_eq!(serde_json::from_str::<Spelling>(&uk).unwrap(), Spelling::Uk);
    }
}
