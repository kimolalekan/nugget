//! Small formatting helpers shared by views.

use chrono::{Local, TimeZone};

/// `14930` → `14,930`.
pub fn format_count(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A filename-safe version of a book title.
/// Minutes a script runs when read aloud, rounded to the nearest minute.
pub fn runtime_minutes(words: u32) -> u32 {
    let per_minute = nugget_core::SPOKEN_WORDS_PER_MINUTE as u32;
    (words + per_minute / 2) / per_minute
}

pub fn runtime_label(words: u32) -> String {
    if words == 0 {
        return "0 min".into();
    }
    let seconds = words as u64 * 60 / nugget_core::SPOKEN_WORDS_PER_MINUTE as u64;
    if seconds < 60 {
        return format!("{} sec", seconds.max(5));
    }
    let minutes = runtime_minutes(words);
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} hr {} min", minutes / 60, minutes % 60)
    }
}

pub fn sanitize_filename(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.trim_matches(['.', '-', ' ']).to_string();
    if cleaned.is_empty() {
        "Untitled".into()
    } else {
        cleaned
    }
}

/// The first letter of a title, for the recent-project tiles.
pub fn initial(title: &str) -> String {
    title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

/// "Today, 10:42", "Yesterday", "3 Dec".
pub fn relative_time(timestamp: i64) -> String {
    let Some(dt) = Local.timestamp_opt(timestamp, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let date = dt.date_naive();
    if date == today {
        format!("Today, {}", dt.format("%H:%M"))
    } else if Some(date) == today.pred_opt() {
        "Yesterday".to_string()
    } else if date.format("%Y").to_string() == today.format("%Y").to_string() {
        dt.format("%-d %b").to_string()
    } else {
        dt.format("%-d %b %Y").to_string()
    }
}

/// "10:42" for the status bar.
pub fn clock_time(timestamp: i64) -> String {
    Local
        .timestamp_opt(timestamp, 0)
        .single()
        .map(|dt| dt.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// True when the project lives in iCloud Drive.
pub fn is_in_cloud(path: &std::path::Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("Mobile Documents") || text.contains("com~apple~CloudDocs")
}

#[cfg(test)]
mod tests {
    use super::{runtime_label, runtime_minutes};

    #[test]
    fn script_minutes_round_to_the_nearest_minute() {
        assert_eq!(runtime_minutes(0), 0);
        assert_eq!(runtime_minutes(74), 0);
        assert_eq!(runtime_minutes(75), 1);
        assert_eq!(runtime_minutes(224), 1);
        assert_eq!(runtime_minutes(225), 2);
    }

    #[test]
    fn runtime_label_keeps_seconds_under_a_minute() {
        assert_eq!(runtime_label(74), "29 sec");
        assert_eq!(runtime_label(150), "1 min");
    }
}
