//! Kitten TTS runs in-process with ONNX Runtime after its model has been
//! installed. The model is a small StyleTTS 2 export phonemized with eSpeak.
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};

use nugget_ai::speech::VoiceGender;
use ort::session::Session;
use ort::value::Tensor;
use regex::Regex;

pub const REVISION: &str = "c02725660cea441db4c383af69f1f26f5cd00947";
const REPO: &str = "KittenML/kitten-tts-mini-0.8";
const MODEL_FILE: &str = "kitten_tts_mini_v0_8.onnx";
const VOICES_FILE: &str = "voices.npz";
const FILES: &[(&str, u64)] = &[
    ("config.json", 470),
    (MODEL_FILE, 78_268_016),
    (VOICES_FILE, 3_278_902),
];
const CHUNK_CHARS: usize = 400;
/// Samples of silence the model appends to every chunk.
const TRIM_SAMPLES: usize = 5_000;

static MODEL: Mutex<Option<Model>> = Mutex::new(None);
static INSTALL: Mutex<()> = Mutex::new(());

static SENTENCE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^.!?]+[.!?]*").expect("valid sentence regex"));
static WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\w+|[^\w\s]").expect("valid token regex"));
static SHAPE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"'shape':\s*\((\d+),\s*(\d+)\)").expect("valid shape regex"));
static CURRENCY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$(\d+)(?:\.(\d{2}))?").expect("valid currency regex"));
static DECIMAL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d+)\.(\d+)\b").expect("valid decimal regex"));
static NUMBER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d+)\b").expect("valid number regex"));
static SPACE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid whitespace regex"));

fn directory() -> PathBuf {
    crate::paths::config_dir()
        .join("models/kitten")
        .join(REVISION)
}

pub fn installed() -> bool {
    let root = directory();
    root.join("ready").is_file()
        && FILES
            .iter()
            .all(|(file, size)| fs::metadata(root.join(file)).is_ok_and(|meta| meta.len() == *size))
}

/// The official KittenTTS 0.8 Mini voice pair: Bella (female, warm) and
/// Jasper (male, narrator).
pub fn voice(gender: VoiceGender) -> (&'static str, &'static str, &'static str) {
    match gender {
        VoiceGender::Female => ("Bella", "en", "Bella"),
        VoiceGender::Male => ("Jasper", "en", "Jasper"),
    }
}

pub fn total_bytes() -> u64 {
    FILES.iter().map(|(_, size)| size).sum()
}

pub fn install(mut progress: impl FnMut(u64)) -> Result<(), String> {
    let _guard = INSTALL.lock().map_err(|e| e.to_string())?;
    if installed() {
        return Ok(());
    }
    let root = directory();
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(600))
            .build()?;
        fs::create_dir_all(&root)?;
        let mut received = 0;
        let mut buffer = [0; 64 * 1024];
        for &(name, size) in FILES {
            let response = client
                .get(format!(
                    "https://huggingface.co/{REPO}/resolve/{REVISION}/{name}"
                ))
                .send()?
                .error_for_status()?;
            let mut output = fs::File::create(root.join(name))?;
            let mut input = response.take(size + 1);
            let mut written = 0;
            loop {
                let count = input.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                output.write_all(&buffer[..count])?;
                written += count as u64;
                progress(received + written.min(size));
            }
            if written != size {
                return Err(format!("Incomplete Kitten download: {name}").into());
            }
            received += written;
        }
        fs::write(root.join("ready"), [])?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(root);
    }
    result.map_err(|e| e.to_string())
}

pub fn synthesize(text: &str, voice: &str, speed: f32) -> Result<Vec<i16>, String> {
    if !installed() {
        return Err("Download Kitten in Read aloud settings first.".into());
    }
    let mut model = MODEL.lock().map_err(|e| e.to_string())?;
    if model.is_none() {
        *model = Some(load_model(&directory())?);
    }
    let model = model.as_mut().expect("model loaded");
    let text = preprocess(text);
    let mut audio = Vec::new();
    for chunk in chunk_text(&text, CHUNK_CHARS) {
        audio.extend(synthesize_chunk(model, &chunk, voice, speed)?);
    }
    if audio.is_empty() {
        return Err("Kitten returned no audio".into());
    }
    Ok(audio
        .into_iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect())
}

struct Model {
    session: Session,
    voices: HashMap<String, VoiceData>,
}

struct VoiceData {
    rows: usize,
    cols: usize,
    data: Vec<f32>,
}

fn load_model(root: &Path) -> Result<Model, String> {
    let session = Session::builder()
        .map_err(|e| format!("Couldn't start ONNX Runtime: {e}"))?
        .commit_from_file(root.join(MODEL_FILE))
        .map_err(|e| format!("Couldn't load the Kitten model: {e}"))?;
    let voices = load_voices(&root.join(VOICES_FILE))?;
    Ok(Model { session, voices })
}

fn load_voices(path: &Path) -> Result<HashMap<String, VoiceData>, String> {
    let file = fs::File::open(path).map_err(|e| format!("Couldn't open Kitten voices: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Couldn't read Kitten voices archive: {e}"))?;
    let mut voices = HashMap::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("Couldn't read a Kitten voice: {e}"))?;
        let name = entry
            .name()
            .strip_suffix(".npy")
            .unwrap_or(entry.name())
            .to_string();
        let mut buffer = Vec::new();
        entry
            .read_to_end(&mut buffer)
            .map_err(|e| format!("Couldn't read Kitten voice {name}: {e}"))?;
        voices.insert(
            name.clone(),
            parse_npy(&buffer).map_err(|e| format!("Couldn't parse Kitten voice {name}: {e}"))?,
        );
    }
    Ok(voices)
}

fn parse_npy(data: &[u8]) -> Result<VoiceData, String> {
    if data.len() < 10 || &data[..6] != b"\x93NUMPY" {
        return Err("not an NPY file".into());
    }
    let major = data[6];
    let (header_len, header_start) = if major == 1 {
        (usize::from(u16::from_le_bytes([data[8], data[9]])), 10)
    } else {
        if data.len() < 12 {
            return Err("short NPY header".into());
        }
        (
            u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize,
            12,
        )
    };
    let header_end = header_start + header_len;
    let header = data
        .get(header_start..header_end)
        .ok_or("truncated NPY header")?;
    let header = std::str::from_utf8(header).map_err(|_| "NPY header isn't UTF-8")?;
    let caps = SHAPE_RE.captures(header).ok_or("missing NPY shape")?;
    let rows: usize = caps[1].parse().map_err(|_| "bad NPY row count")?;
    let cols: usize = caps[2].parse().map_err(|_| "bad NPY column count")?;
    let expected = rows
        .checked_mul(cols)
        .and_then(|count| count.checked_mul(4))
        .ok_or("NPY array is too large")?;
    let body = data
        .get(header_end..header_end + expected)
        .ok_or("truncated NPY data")?;
    let values: Vec<f32> = body
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();
    Ok(VoiceData {
        rows,
        cols,
        data: values,
    })
}

fn resolve_voice(voice: &str) -> Option<&'static str> {
    let internal = [
        "expr-voice-2-m",
        "expr-voice-2-f",
        "expr-voice-3-m",
        "expr-voice-3-f",
        "expr-voice-4-m",
        "expr-voice-4-f",
        "expr-voice-5-m",
        "expr-voice-5-f",
    ];
    if let Some(&found) = internal.iter().find(|&&name| name == voice) {
        return Some(found);
    }
    [
        ("Bella", "expr-voice-2-f"),
        ("Jasper", "expr-voice-2-m"),
        ("Luna", "expr-voice-3-f"),
        ("Bruno", "expr-voice-3-m"),
        ("Rosie", "expr-voice-4-f"),
        ("Hugo", "expr-voice-4-m"),
        ("Kiki", "expr-voice-5-f"),
        ("Leo", "expr-voice-5-m"),
    ]
    .into_iter()
    .find(|(friendly, _)| friendly.eq_ignore_ascii_case(voice))
    .map(|(_, internal)| internal)
}

fn synthesize_chunk(
    model: &mut Model,
    text: &str,
    voice: &str,
    speed: f32,
) -> Result<Vec<f32>, String> {
    let internal = resolve_voice(voice).ok_or_else(|| format!("Unknown Kitten voice: {voice}"))?;
    let phonemes = phonemize(text)?;
    let tokens = text_to_token_ids(&phonemes);
    let style = {
        let voice_data = model
            .voices
            .get(internal)
            .ok_or_else(|| format!("Kitten voice {internal} isn't in voices.npz"))?;
        if voice_data.rows == 0 || voice_data.cols == 0 {
            return Err("Kitten voice data is empty".into());
        }
        let row = text.chars().count().min(voice_data.rows - 1);
        let start = row * voice_data.cols;
        voice_data
            .data
            .get(start..start + voice_data.cols)
            .ok_or("Kitten voice data is truncated")?
            .to_vec()
    };
    let n_tokens = tokens.len();
    let input_ids = Tensor::from_array(([1usize, n_tokens], tokens))
        .map_err(|e| format!("Couldn't prepare Kitten text input: {e}"))?;
    let style = Tensor::from_array(([1usize, style.len()], style))
        .map_err(|e| format!("Couldn't prepare Kitten voice input: {e}"))?;
    let speed = Tensor::from_array(([1usize], vec![speed]))
        .map_err(|e| format!("Couldn't prepare Kitten speed input: {e}"))?;
    let outputs = model
        .session
        .run(ort::inputs![input_ids, style, speed])
        .map_err(|e| format!("Kitten synthesis failed: {e}"))?;
    let output = &outputs[0];
    let (_, audio) = output
        .try_extract_tensor::<f32>()
        .map_err(|e| format!("Kitten returned an unexpected output: {e}"))?;
    let keep = audio.len().saturating_sub(TRIM_SAMPLES);
    if keep == 0 {
        return Ok(Vec::new());
    }
    Ok(audio[..keep].to_vec())
}

fn phonemize(text: &str) -> Result<String, String> {
    if let Ok(sentences) = espeak_rs::text_to_phonemes(text, "en-us", None, true, false)
        && !sentences.is_empty()
    {
        return Ok(sentences.join(" "));
    }
    let output = std::process::Command::new("espeak-ng")
        .args(["--ipa", "-q", "--sep=", "-v", "en-us", text])
        .output()
        .map_err(|e| format!("Kitten TTS needs eSpeak to phonemize text: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "eSpeak failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim()
        .replace('\n', " "))
}

fn symbol_table() -> HashMap<char, i64> {
    let pad = "$";
    let punctuation = ";:,.!?¡¿—…\"«»\"\" ";
    let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let letters_ipa = "ɑɐɒæɓʙβɔɕçɗɖðʤəɘɚɛɜɝɞɟʄɡɠɢʛɦɧħɥʜɨɪʝɭɬɫɮʟɱɯɰŋɳɲɴøɵɸθœɶʘɹɺɾɻʀʁɽʂʃʈʧʉʊʋⱱʌɣɤʍχʎʏʑʐʒʔʡʕʢǀǁǂǃˈˌːˑʼʴʰʱʲʷˠˤ˞↓↑→↗↘'̩'ᵻ";
    // Keep the first index for characters listed twice (matching the model's
    // Python symbol table).
    let mut table = HashMap::new();
    for (index, ch) in pad
        .chars()
        .chain(punctuation.chars())
        .chain(letters.chars())
        .chain(letters_ipa.chars())
        .enumerate()
    {
        table.entry(ch).or_insert(index as i64);
    }
    table
}

fn text_to_token_ids(phonemes: &str) -> Vec<i64> {
    static TABLE: LazyLock<HashMap<char, i64>> = LazyLock::new(symbol_table);
    let joined = WORD_RE
        .find_iter(phonemes)
        .map(|found| found.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut ids = vec![0];
    for ch in joined.chars() {
        if let Some(&index) = TABLE.get(&ch) {
            ids.push(index);
        }
    }
    ids.push(10);
    ids.push(0);
    ids
}

fn chunk_text(text: &str, max_len: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    for sentence in SENTENCE_RE
        .find_iter(text)
        .map(|found| found.as_str().trim())
        .filter(|sentence| !sentence.is_empty())
    {
        if sentence.chars().count() <= max_len {
            chunks.push(ensure_punctuation(sentence));
            continue;
        }
        let mut current = String::new();
        for word in sentence.split_whitespace() {
            let extra = if current.is_empty() {
                word.chars().count()
            } else {
                word.chars().count() + 1
            };
            if current.chars().count() + extra <= max_len {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
            } else {
                if !current.is_empty() {
                    chunks.push(ensure_punctuation(&current));
                }
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            chunks.push(ensure_punctuation(&current));
        }
    }
    chunks
}

fn ensure_punctuation(text: &str) -> String {
    let text = text.trim();
    match text.chars().last() {
        Some(last) if ".!?,;:".contains(last) => text.to_string(),
        Some(_) => format!("{text},"),
        None => String::new(),
    }
}

// The small text preprocessor below is adapted from KittenTTS's Python
// preprocessor via kitten-tts-rs (Apache-2.0).

fn preprocess(text: &str) -> String {
    let spaced = CURRENCY_RE
        .replace_all(text, |caps: &regex::Captures| {
            let dollars: i64 = caps[1].parse().unwrap_or(0);
            let cents = caps
                .get(2)
                .map_or(0, |value| value.as_str().parse().unwrap_or(0));
            let mut result = number_to_words(dollars);
            result.push_str(if dollars == 1 { " dollar" } else { " dollars" });
            if cents > 0 {
                result.push_str(" and ");
                result.push_str(&number_to_words(cents));
                result.push_str(if cents == 1 { " cent" } else { " cents" });
            }
            result
        })
        .into_owned();
    let decimaled = DECIMAL_RE
        .replace_all(&spaced, |caps: &regex::Captures| {
            let whole = number_to_words(caps[1].parse().unwrap_or(0));
            let digits = caps[2]
                .chars()
                .filter_map(|ch| ch.to_digit(10))
                .map(|digit| DIGIT_WORDS[digit as usize])
                .collect::<Vec<_>>()
                .join(" ");
            format!("{whole} point {digits}")
        })
        .into_owned();
    let expanded = NUMBER_RE
        .replace_all(&decimaled, |caps: &regex::Captures| {
            let number: i64 = caps[1].parse().unwrap_or(0);
            number_to_words(number)
        })
        .into_owned();
    SPACE_RE.replace_all(&expanded, " ").trim().to_string()
}

const DIGIT_WORDS: [&str; 10] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];
const ONES: &[&str] = &[
    "",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: &[&str] = &[
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const SCALE: &[&str] = &["", "thousand", "million", "billion", "trillion"];

fn three_digits_to_words(n: u64) -> String {
    if n == 0 {
        return String::new();
    }
    let mut parts = Vec::new();
    let hundreds = n / 100;
    let remainder = n % 100;
    if hundreds > 0 {
        parts.push(format!("{} hundred", ONES[hundreds as usize]));
    }
    if remainder < 20 {
        if remainder > 0 {
            parts.push(ONES[remainder as usize].to_string());
        }
    } else {
        let tens_word = TENS[(remainder / 10) as usize];
        let ones_word = ONES[(remainder % 10) as usize];
        if ones_word.is_empty() {
            parts.push(tens_word.to_string());
        } else {
            parts.push(format!("{tens_word}-{ones_word}"));
        }
    }
    parts.join(" ")
}

fn number_to_words(n: i64) -> String {
    if n == 0 {
        return "zero".to_string();
    }
    if n < 0 {
        return format!("negative {}", number_to_words(-n));
    }
    let n = n as u64;
    if (100..=9999).contains(&n) && n.is_multiple_of(100) && !n.is_multiple_of(1000) {
        let hundreds = n / 100;
        if hundreds < 20 {
            return format!("{} hundred", ONES[hundreds as usize]);
        }
    }
    let mut parts = Vec::new();
    let mut value = n;
    for scale in SCALE {
        let chunk = value % 1000;
        if chunk > 0 {
            let words = three_digits_to_words(chunk);
            if scale.is_empty() {
                parts.push(words);
            } else {
                parts.push(format!("{words} {scale}"));
            }
        }
        value /= 1000;
        if value == 0 {
            break;
        }
    }
    parts.reverse();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_voice_has_an_alias() {
        for gender in [VoiceGender::Female, VoiceGender::Male] {
            let (id, _, _) = voice(gender);
            assert!(resolve_voice(id).is_some());
        }
    }

    #[test]
    fn token_ids_have_start_end_and_padding() {
        let ids = text_to_token_ids("həlˈoʊ");
        assert_eq!(ids[0], 0);
        assert_eq!(&ids[ids.len() - 2..], &[10, 0]);
    }

    #[test]
    fn punctuation_terminates_a_chunk() {
        assert_eq!(ensure_punctuation(" hello "), "hello,");
        assert_eq!(ensure_punctuation("hello."), "hello.");
    }

    #[test]
    fn numbers_become_words() {
        assert_eq!(number_to_words(42), "forty-two");
        assert_eq!(preprocess("I have 2 apples"), "I have two apples");
        assert_eq!(preprocess("Pi is 3.14"), "Pi is three point one four");
    }

    #[test]
    #[ignore = "downloads the Kitten model"]
    fn installs_and_synthesizes() {
        if !installed() {
            let mut last = 0;
            install(|bytes| last = bytes).expect("install Kitten");
            assert_eq!(last, total_bytes());
        }
        assert!(installed());
        for (voice, gender) in [
            ("Bella", VoiceGender::Female),
            ("Jasper", VoiceGender::Male),
        ] {
            let samples = synthesize(
                "Every book begins with a question. This is how I would read yours.",
                voice,
                1.0,
            )
            .expect("synthesize");
            assert!(
                samples.len() > 24_000,
                "{voice} produced only {} samples",
                samples.len()
            );
            let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(peak > 1_000, "{voice} produced near-silence");
            eprintln!("{:?} ({voice}): {} samples", gender, samples.len());
        }
    }
}
