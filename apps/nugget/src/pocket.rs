//! Pocket TTS runs on CPU with Candle after its model has been installed.
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

use nugget_ai::speech::VoiceGender;
use pocket_tts::TTSModel;
use pocket_tts::voice_state::ModelState;

pub const REVISION: &str = "0fc18535ef60b43603130f82832a2b6dbbe6b04b";
const REPO: &str = "kyutai/pocket-tts-without-voice-cloning";
const WEIGHTS_FILE: &str = "tts_b6369a24.safetensors";
const TOKENIZER_FILE: &str = "tokenizer.json";
const FILES: &[(&str, u64)] = &[
    (WEIGHTS_FILE, 235_738_732),
    (TOKENIZER_FILE, 245_020),
    // Official Kyutai TTS voices: Fantine (female, reading) and Alba (male,
    // reading), both licensed CC-BY-4.0.
    ("embeddings/fantine.safetensors", 540_760),
    ("embeddings/alba.safetensors", 512_088),
];
const CONFIG: &str = include_str!("pocket_config.yaml");

static MODEL: Mutex<Option<Model>> = Mutex::new(None);
static INSTALL: Mutex<()> = Mutex::new(());

fn directory() -> PathBuf {
    crate::paths::config_dir()
        .join("models/pocket")
        .join(REVISION)
}

pub fn installed() -> bool {
    let root = directory();
    root.join("ready").is_file()
        && FILES
            .iter()
            .all(|(file, size)| fs::metadata(root.join(file)).is_ok_and(|meta| meta.len() == *size))
}

pub fn voice(gender: VoiceGender) -> (&'static str, &'static str, &'static str) {
    match gender {
        VoiceGender::Female => ("fantine", "en", "Fantine"),
        VoiceGender::Male => ("alba", "en", "Alba"),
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
            let target = root.join(name);
            if fs::metadata(&target).is_ok_and(|meta| meta.len() == size) {
                received += size;
                progress(received);
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let response = client
                .get(format!(
                    "https://huggingface.co/{REPO}/resolve/{REVISION}/{name}"
                ))
                .send()?
                .error_for_status()?;
            let mut output = fs::File::create(target)?;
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
                return Err(format!("Incomplete Pocket download: {name}").into());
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

pub fn synthesize(text: &str, voice: &str, _speed: f32) -> Result<Vec<i16>, String> {
    if !installed() {
        return Err("Download Pocket in Read aloud settings first.".into());
    }
    let internal = resolve_voice(voice).ok_or_else(|| format!("Unknown Pocket voice: {voice}"))?;
    let mut model = MODEL.lock().map_err(|e| e.to_string())?;
    if model.is_none() {
        *model = Some(load_model(&directory())?);
    }
    let model = model.as_mut().expect("model loaded");
    if !model.voices.contains_key(internal) {
        let path = directory().join(format!("embeddings/{internal}.safetensors"));
        let state = model
            .model
            .get_voice_state_from_prompt_file(&path)
            .map_err(|e| format!("Couldn't load Pocket voice {internal}: {e}"))?;
        model.voices.insert(internal, state);
    }
    let state = model
        .voices
        .get(internal)
        .ok_or_else(|| format!("Pocket voice {internal} isn't loaded"))?;
    let audio = model
        .model
        .generate(text, state)
        .map_err(|e| format!("Pocket synthesis failed: {e}"))?;
    let audio = audio
        .flatten_all()
        .map_err(|e| format!("Pocket returned an unexpected output: {e}"))?
        .to_vec1::<f32>()
        .map_err(|e| format!("Pocket returned an unexpected output: {e}"))?;
    if audio.is_empty() {
        return Err("Pocket returned no audio".into());
    }
    Ok(audio
        .into_iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect())
}

struct Model {
    model: TTSModel,
    voices: HashMap<&'static str, ModelState>,
}

fn resolve_voice(voice: &str) -> Option<&'static str> {
    if voice.eq_ignore_ascii_case("fantine") {
        return Some("fantine");
    }
    if voice.eq_ignore_ascii_case("alba") {
        return Some("alba");
    }
    None
}

fn load_model(root: &std::path::Path) -> Result<Model, String> {
    let weights = fs::read(root.join(WEIGHTS_FILE))
        .map_err(|e| format!("Couldn't read Pocket weights: {e}"))?;
    let tokenizer = fs::read(root.join(TOKENIZER_FILE))
        .map_err(|e| format!("Couldn't read Pocket tokenizer: {e}"))?;
    let model = TTSModel::load_from_bytes(CONFIG.as_bytes(), &weights, &tokenizer)
        .map_err(|e| format!("Couldn't load the Pocket model: {e}"))?;
    Ok(Model {
        model,
        voices: HashMap::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_voice_has_a_pack() {
        for gender in [VoiceGender::Female, VoiceGender::Male] {
            let (id, _, _) = voice(gender);
            assert_eq!(resolve_voice(id), Some(id));
            assert!(
                FILES
                    .iter()
                    .any(|(name, _)| *name == format!("embeddings/{id}.safetensors"))
            );
        }
    }

    #[test]
    #[ignore = "downloads the Pocket model"]
    fn installs_and_synthesizes() {
        if !installed() {
            let mut last = 0;
            install(|bytes| last = bytes).expect("install Pocket");
            assert_eq!(last, total_bytes());
        }
        assert!(installed());
        for (voice, gender) in [
            ("fantine", VoiceGender::Female),
            ("alba", VoiceGender::Male),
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
