//! Publishing details (ISBNs, imprint, edition, credits) and the copyright
//! page built from them. Screenplays use the draft fields instead.

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use crate::project::Book;

/// Everything on the copyright page except the title and author, which
/// live on [`Book`]. The paperback ISBN is `Book::isbn`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publishing {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub isbn_hardcover: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub isbn_ebook: String,
    /// Publisher or imprint. Empty means the author.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    /// Copyright year. Unset means the year of export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// "First edition" when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub edition: String,
    /// "All rights reserved." when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rights: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover_credit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub editor_credit: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub illustrator_credit: String,
    // Screenplays.
    /// "Revised draft, 7 Dec 2026".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    /// Source material ("Based on the novel by…").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub based_on: String,
    /// Contact details for the title page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contact: String,
    /// Registration number (WGA or similar).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub registration: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IsbnError {
    #[error("An ISBN has 13 digits (or 10 for older ones).")]
    Length,
    #[error("This ISBN's last digit doesn't match. Check for a typo.")]
    CheckDigit,
}

/// Normalises an ISBN typed with or without hyphens or spaces. ISBN-10s are
/// converted to ISBN-13. Empty input is `Ok(None)`.
pub fn normalize_isbn(text: &str) -> Result<Option<String>, IsbnError> {
    let cleaned: String = text
        .trim()
        .trim_start_matches("ISBN")
        .trim_start_matches(':')
        .chars()
        .filter(|ch| !matches!(ch, '-' | ' ' | '\u{2010}'..='\u{2015}'))
        .collect::<String>()
        .to_ascii_uppercase();
    if cleaned.is_empty() {
        return Ok(None);
    }
    match cleaned.len() {
        13 if cleaned.chars().all(|c| c.is_ascii_digit()) => {
            if isbn13_check(&cleaned[..12]) == cleaned.as_bytes()[12] - b'0' {
                Ok(Some(cleaned))
            } else {
                Err(IsbnError::CheckDigit)
            }
        }
        10 if cleaned[..9].chars().all(|c| c.is_ascii_digit())
            && cleaned[9..].chars().all(|c| c.is_ascii_digit() || c == 'X') =>
        {
            let sum: u32 = cleaned[..9]
                .bytes()
                .enumerate()
                .map(|(i, b)| (10 - i as u32) * u32::from(b - b'0'))
                .sum();
            let check = (11 - sum % 11) % 11;
            let given = match cleaned.as_bytes()[9] {
                b'X' => 10,
                digit => u32::from(digit - b'0'),
            };
            if check != given {
                return Err(IsbnError::CheckDigit);
            }
            let body = format!("978{}", &cleaned[..9]);
            let digit = isbn13_check(&body);
            Ok(Some(format!("{body}{digit}")))
        }
        _ => Err(IsbnError::Length),
    }
}

fn isbn13_check(first12: &str) -> u8 {
    let sum: u32 = first12
        .bytes()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

/// The lines of the copyright page, in order. Empty lines separate groups.
pub fn copyright_lines(book: &Book) -> Vec<String> {
    let p = &book.publishing;
    let year = p.year.unwrap_or_else(|| chrono::Utc::now().year());
    let holder = if book.author.trim().is_empty() {
        p.publisher.trim().to_string()
    } else {
        book.author.trim().to_string()
    };
    let mut lines = Vec::new();
    lines.push(if holder.is_empty() {
        format!("Copyright © {year}")
    } else {
        format!("Copyright © {year} {holder}")
    });
    lines.push(if p.rights.trim().is_empty() {
        "All rights reserved.".to_string()
    } else {
        p.rights.trim().to_string()
    });
    lines.push(String::new());
    if !p.publisher.trim().is_empty() {
        lines.push(format!("Published by {}", p.publisher.trim()));
    }
    lines.push(if p.edition.trim().is_empty() {
        "First edition".to_string()
    } else {
        p.edition.trim().to_string()
    });
    let credits = [
        ("Cover design by", &p.cover_credit),
        ("Edited by", &p.editor_credit),
        ("Illustrations by", &p.illustrator_credit),
    ];
    let credit_lines: Vec<String> = credits
        .iter()
        .filter(|(_, name)| !name.trim().is_empty())
        .map(|(label, name)| format!("{label} {}", name.trim()))
        .collect();
    if !credit_lines.is_empty() {
        lines.push(String::new());
        lines.extend(credit_lines);
    }
    let isbns = [
        ("paperback", &book.isbn),
        ("hardcover", &p.isbn_hardcover),
        ("ebook", &p.isbn_ebook),
    ];
    let isbn_lines: Vec<String> = isbns
        .iter()
        .filter(|(_, isbn)| !isbn.trim().is_empty())
        .map(|(format, isbn)| format!("ISBN {} ({format})", isbn.trim()))
        .collect();
    if !isbn_lines.is_empty() {
        lines.push(String::new());
        lines.extend(isbn_lines);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isbns_are_checked_and_normalised() {
        assert_eq!(
            normalize_isbn("978-0-306-40615-7"),
            Ok(Some("9780306406157".into()))
        );
        assert_eq!(
            normalize_isbn("0-306-40615-2"),
            Ok(Some("9780306406157".into()))
        );
        assert_eq!(
            normalize_isbn("ISBN 978 0 306 40615 7")
                .ok()
                .flatten()
                .as_deref(),
            Some("9780306406157")
        );
        assert_eq!(
            normalize_isbn("978-0-306-40615-8"),
            Err(IsbnError::CheckDigit)
        );
        assert_eq!(normalize_isbn("12345"), Err(IsbnError::Length));
        assert_eq!(normalize_isbn("  "), Ok(None));
        assert_eq!(
            normalize_isbn("0-8044-2957-X"),
            Ok(Some("9780804429573".into()))
        );
    }
}
