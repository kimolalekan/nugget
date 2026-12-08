//! Platform services Nugget needs from the OS, behind small traits so the
//! editor and app can be tested headless.
//!
//! - [`SpellChecker`]: macOS `NSSpellChecker` in production, [`fakes::WordListSpellChecker`] in tests.
//! - [`SecretStore`]: the macOS Keychain (via `keyring`) for API keys.
//! - [`speak`]: the operating system's built-in speech synthesis.

use std::ops::Range;

pub mod keychain;
pub use keychain::KeychainStore;
#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;

/// Finds misspelled words. Ranges are UTF-8 byte ranges into the input.
pub trait SpellChecker {
    fn misspelled(&self, text: &str) -> Vec<Range<usize>>;
    fn suggestions(&self, word: &str) -> Vec<String>;
    /// Adds a word to the user's dictionary so it is no longer flagged.
    fn learn(&self, word: &str);
}

/// A spellchecker that flags nothing. Used where no platform checker exists.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSpellChecker;

impl SpellChecker for NoSpellChecker {
    fn misspelled(&self, _text: &str) -> Vec<Range<usize>> {
        Vec::new()
    }
    fn suggestions(&self, _word: &str) -> Vec<String> {
        Vec::new()
    }
    fn learn(&self, _word: &str) {}
}

/// The best spellchecker available on this platform.
pub fn system_spell_checker() -> Box<dyn SpellChecker> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacSpellChecker::new())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(NoSpellChecker)
    }
}

/// Speaks `text` with the operating system's built-in voice.
///
/// This is deliberately small; a richer narration pipeline can replace it
/// later without changing callers.
pub fn speak(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }

    #[cfg(target_os = "macos")]
    {
        // A leading space keeps prose that begins with `-` from looking like
        // a command-line flag to `say`.
        let _ = std::process::Command::new("/usr/bin/say")
            .arg(format!(" {text}"))
            .spawn();
    }

    #[cfg(target_os = "linux")]
    {
        if std::process::Command::new("spd-say")
            .arg(text)
            .spawn()
            .is_err()
        {
            let _ = std::process::Command::new("espeak").arg(text).spawn();
        }
    }

    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{}')",
            text.replace('\'', "''")
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .spawn();
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = text;
    }
}

/// Renders `text` to a WAV file with the operating system's voice, so it can
/// be played (and highlighted) like an AI voice clip. Used when no voice
/// provider key is set. `speed` is relative (1.0 is the system default).
pub fn system_voice_to_wav(
    text: &str,
    female: bool,
    speed: f32,
    out: &std::path::Path,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "nothing to read"));
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Text goes through a file so long passages and leading dashes are safe.
    let input = out.with_extension("txt");
    std::fs::write(&input, text)?;
    let status = system_voice_command(&input, female, speed, out)?.status();
    let _ = std::fs::remove_file(&input);
    match status {
        Ok(status) if status.success() && out.exists() => Ok(()),
        Ok(status) => Err(Error::other(format!("the system voice failed ({status})"))),
        Err(err) => Err(err),
    }
}

#[cfg(target_os = "macos")]
fn system_voice_command(
    input: &std::path::Path,
    female: bool,
    speed: f32,
    out: &std::path::Path,
) -> std::io::Result<std::process::Command> {
    let mut command = std::process::Command::new("/usr/bin/say");
    command
        .arg("--file-format=WAVE")
        .arg("--data-format=LEI16@24000")
        .arg("-r")
        .arg(format!("{}", (175.0 * speed).round() as u32))
        .arg("-o")
        .arg(out)
        .arg("-f")
        .arg(input);
    if let Some(voice) = mac_voice(female) {
        command.arg("-v").arg(voice);
    }
    Ok(command)
}

/// A natural-sounding installed English voice of the wanted gender.
#[cfg(target_os = "macos")]
fn mac_voice(female: bool) -> Option<String> {
    const FEMALE: &[&str] = &[
        "Samantha", "Ava", "Allison", "Susan", "Karen", "Moira", "Tessa",
    ];
    const MALE: &[&str] = &["Daniel", "Alex", "Tom", "Aaron", "Fred", "Rishi", "Arthur"];
    let output = std::process::Command::new("/usr/bin/say")
        .args(["-v", "?"])
        .output()
        .ok()?;
    let listing = String::from_utf8_lossy(&output.stdout);
    let installed: Vec<&str> = listing
        .lines()
        .filter(|line| line.contains("en_") || line.contains("en-"))
        .filter_map(|line| line.split("  ").next())
        .map(str::trim)
        .collect();
    let wanted = if female { FEMALE } else { MALE };
    wanted
        .iter()
        .find(|name| {
            installed
                .iter()
                .any(|voice| voice == *name || voice.starts_with(&format!("{name} (")))
        })
        .map(|name| name.to_string())
}

#[cfg(target_os = "linux")]
fn system_voice_command(
    input: &std::path::Path,
    female: bool,
    speed: f32,
    out: &std::path::Path,
) -> std::io::Result<std::process::Command> {
    let mut command = std::process::Command::new("espeak-ng");
    command
        .arg("-v")
        .arg(if female { "en+f3" } else { "en+m3" })
        .arg("-s")
        .arg(format!("{}", (165.0 * speed).round() as u32))
        .arg("-w")
        .arg(out)
        .arg("-f")
        .arg(input);
    Ok(command)
}

#[cfg(target_os = "windows")]
fn system_voice_command(
    input: &std::path::Path,
    female: bool,
    speed: f32,
    out: &std::path::Path,
) -> std::io::Result<std::process::Command> {
    let rate = (((speed - 1.0) * 10.0).round() as i32).clamp(-10, 10);
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         try {{ $s.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::{}) }} catch {{}}; \
         $s.Rate = {rate}; $s.SetOutputToWaveFile('{}'); $s.Speak([IO.File]::ReadAllText('{}')); $s.Dispose()",
        if female { "Female" } else { "Male" },
        out.display().to_string().replace('\'', "''"),
        input.display().to_string().replace('\'', "''"),
    );
    let mut command = std::process::Command::new("powershell");
    command.args(["-NoProfile", "-Command", &script]);
    Ok(command)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn system_voice_command(
    _input: &std::path::Path,
    _female: bool,
    _speed: f32,
    _out: &std::path::Path,
) -> std::io::Result<std::process::Command> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "no system voice on this platform",
    ))
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("no secret stored for {0}")]
    NotFound(String),
    #[error("secret store unavailable: {0}")]
    Unavailable(String),
}

/// Stores API keys and other secrets outside project files.
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<String, SecretError>;
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, name: &str) -> Result<(), SecretError>;
}

/// Converts a UTF-16 code-unit range in `text` to a UTF-8 byte range.
pub fn utf16_to_utf8_range(text: &str, range: Range<usize>) -> Range<usize> {
    let mut utf16 = 0;
    let mut start = text.len();
    let mut end = text.len();
    for (byte, ch) in text.char_indices() {
        if utf16 == range.start && start == text.len() {
            start = byte;
        }
        if utf16 == range.end {
            end = byte;
            break;
        }
        utf16 += ch.len_utf16();
    }
    start.min(end)..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_utf16_ranges() {
        let text = "Ọlá wonders";
        // "wonders" starts after "Ọlá " = 4 UTF-16 units.
        assert_eq!(&text[utf16_to_utf8_range(text, 4..11)], "wonders");
        assert_eq!(&text[utf16_to_utf8_range(text, 0..3)], "Ọlá");
    }
}
