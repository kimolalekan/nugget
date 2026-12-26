//! Kokoro runs entirely in-process after its model has been installed.
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

use any_tts::{DeviceSelection, ModelType, SynthesisRequest, TtsConfig, TtsModel};
use nugget_ai::speech::VoiceGender;

pub const REVISION: &str = "f3ff3571791e39611d31c381e3a41a3af07b4987";
const FILES: &[(&str, u64)] = &[
    ("config.json", 2351),
    ("kokoro-v1_0.pth", 327_212_226),
    ("voices/af_heart.pt", 523_425),
    ("voices/am_michael.pt", 523_435),
    ("voices/bf_emma.pt", 523_420),
    ("voices/bm_george.pt", 523_430),
];
static MODEL: Mutex<Option<Box<dyn TtsModel>>> = Mutex::new(None);
static INSTALL: Mutex<()> = Mutex::new(());

fn directory() -> PathBuf {
    crate::paths::config_dir()
        .join("models/kokoro")
        .join(REVISION)
}

pub fn installed() -> bool {
    let root = directory();
    root.join("ready").is_file()
        && FILES
            .iter()
            .all(|(file, size)| fs::metadata(root.join(file)).is_ok_and(|meta| meta.len() == *size))
}

pub fn voice(british: bool, gender: VoiceGender) -> (&'static str, &'static str, &'static str) {
    match (british, gender) {
        (false, VoiceGender::Female) => ("af_heart", "en", "Heart"),
        (false, VoiceGender::Male) => ("am_michael", "en", "Michael"),
        (true, VoiceGender::Female) => ("bf_emma", "en-gb", "Emma"),
        (true, VoiceGender::Male) => ("bm_george", "en-gb", "George"),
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
        fs::create_dir_all(root.join("voices"))?;
        let mut received = 0;
        let mut buffer = [0; 64 * 1024];
        for &(name, size) in FILES {
            let response = client
                .get(format!(
                    "https://huggingface.co/hexgrad/Kokoro-82M/resolve/{REVISION}/{name}"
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
                return Err(format!("Incomplete Kokoro download: {name}").into());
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

pub fn synthesize(text: &str, voice: &str, language: &str, speed: f32) -> Result<Vec<i16>, String> {
    if !installed() {
        return Err("Download Kokoro in Read aloud settings first.".into());
    }
    let mut model = MODEL.lock().map_err(|e| e.to_string())?;
    if model.is_none() {
        *model = Some(
            any_tts::load_model(
                TtsConfig::new(ModelType::Kokoro)
                    .with_model_path(directory().to_string_lossy().into_owned())
                    .with_device(DeviceSelection::Cpu),
            )
            .map_err(|e| e.to_string())?,
        );
    }
    let audio = model
        .as_ref()
        .expect("model loaded")
        .synthesize(
            &SynthesisRequest::new(text)
                .with_voice(voice)
                .with_language(language)
                .with_speed(f64::from(speed)),
        )
        .map_err(|e| e.to_string())?;
    if audio.sample_rate != 24_000 || audio.samples.is_empty() {
        return Err("Kokoro returned invalid audio".into());
    }
    Ok(audio
        .samples
        .into_iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_voice_has_a_pack_for_its_accent() {
        for british in [false, true] {
            for gender in [VoiceGender::Female, VoiceGender::Male] {
                let (id, locale, _) = voice(british, gender);
                assert_eq!(locale, if british { "en-gb" } else { "en" });
                assert!(
                    FILES
                        .iter()
                        .any(|(name, _)| *name == format!("voices/{id}.pt"))
                );
            }
        }
    }
}
