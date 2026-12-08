//! Raw PCM and WAV helpers.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use rodio::Source;

use crate::AudioError;

/// Writes 16-bit little-endian mono samples, the voice cache format.
pub fn write_pcm(path: &Path, samples: &[i16]) -> Result<(), AudioError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    // Write to a temporary name first so a half-written clip is never cached.
    let tmp = path.with_extension("part");
    let mut file = File::create(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Reads a clip written by [`write_pcm`].
pub fn read_pcm(path: &Path) -> Result<Vec<i16>, AudioError> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    Ok(bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

/// Length of a mono clip at `rate`.
pub fn pcm_duration(samples: usize, rate: u32) -> Duration {
    if rate == 0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(samples as f64 / rate as f64)
}

/// `duration` of silence, used between stanzas.
pub fn silence(duration: Duration, rate: u32) -> Vec<i16> {
    vec![0; (duration.as_secs_f64() * rate as f64).round() as usize]
}

/// Writes mono 16-bit samples as a WAV file.
pub fn write_wav(path: &Path, samples: &[i16], rate: u32) -> Result<(), AudioError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for sample in samples {
        writer.write_sample(*sample)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Reads a WAV file as mono 16-bit samples, mixing channels down. Used for
/// the system voice, which writes WAV.
pub fn read_wav_mono(path: &Path) -> Result<(Vec<i16>, u32), AudioError> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1_i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect::<Result<_, _>>()?
        }
    };
    let mono = raw
        .chunks(channels)
        .map(|frame| {
            let mixed = frame.iter().sum::<f32>() / frame.len() as f32;
            (mixed.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
        })
        .collect();
    Ok((mono, spec.sample_rate))
}

/// Length of an audio file (WAV, MP3, M4A/AAC). Falls back to decoding the
/// whole file when the container doesn't say.
pub fn duration_of_file(path: &Path) -> Result<Duration, AudioError> {
    let file = File::open(path)?;
    let decoder = rodio::Decoder::try_from(file).map_err(|e| AudioError::Decode(e.to_string()))?;
    if let Some(duration) = decoder.total_duration() {
        return Ok(duration);
    }
    let rate = decoder.sample_rate().get();
    let channels = decoder.channels().get() as u64;
    let samples = decoder.count() as u64;
    Ok(Duration::from_secs_f64(
        samples as f64 / channels.max(1) as f64 / rate.max(1) as f64,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nugget-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir.join(name)
    }

    #[test]
    fn pcm_round_trips() {
        let path = temp("clip.pcm");
        let samples = vec![0, 1, -1, i16::MAX, i16::MIN, 1234];
        write_pcm(&path, &samples).expect("write");
        assert_eq!(read_pcm(&path).expect("read"), samples);
    }

    #[test]
    fn wav_round_trips_and_reports_its_length() {
        let path = temp("clip.wav");
        let samples: Vec<i16> = (0..24_000).map(|i| ((i % 100) * 100) as i16).collect();
        write_wav(&path, &samples, 24_000).expect("write");
        let (read, rate) = read_wav_mono(&path).expect("read");
        assert_eq!(rate, 24_000);
        assert_eq!(read.len(), samples.len());
        let duration = duration_of_file(&path).expect("duration");
        assert!((duration.as_secs_f64() - 1.0).abs() < 0.01, "{duration:?}");
    }

    #[test]
    fn silence_has_the_right_length() {
        assert_eq!(silence(Duration::from_millis(900), 24_000).len(), 21_600);
        assert_eq!(pcm_duration(48_000, 24_000), Duration::from_secs(2));
    }
}
