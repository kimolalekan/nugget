//! Where Nugget keeps things outside a project.

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn documents_dir() -> PathBuf {
    home().join("Documents")
}

/// App settings: `~/Library/Application Support/Nugget` on macOS.
pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let dir = home()
        .join("Library")
        .join("Application Support")
        .join("Nugget");
    #[cfg(not(target_os = "macos"))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("nugget");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Disposable caches: `~/Library/Caches/Nugget` on macOS.
pub fn cache_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    let dir = home().join("Library").join("Caches").join("Nugget");
    #[cfg(not(target_os = "macos"))]
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
        .join("nugget");
    dir
}

/// Generated voice clips for one project, kept outside the project folder so
/// they never bloat snapshots or backups.
pub fn voice_cache_dir(project_root: &std::path::Path) -> PathBuf {
    let id = nugget_core::fingerprint(&project_root.to_string_lossy());
    cache_dir().join("voice").join(id)
}

/// The AI provider config, created from the example on first run.
pub fn ai_config_path() -> PathBuf {
    let path = config_dir().join("ai.toml");
    if !path.exists() {
        let _ = std::fs::write(&path, nugget_ai::AiConfig::example().to_toml());
    }
    path
}

pub fn load_ai_config() -> nugget_ai::AiConfig {
    let mut config = std::fs::read_to_string(ai_config_path())
        .ok()
        .and_then(|text| nugget_ai::AiConfig::from_toml(&text).ok())
        .unwrap_or_else(nugget_ai::AiConfig::example);

    // Bring in providers added since the config was first written, without
    // overwriting any choices the user already made. Placeholder model ids
    // from older example files are replaced with the current default.
    merge_defaults(&mut config, nugget_ai::AiConfig::example());
    config
}

fn merge_defaults(config: &mut nugget_ai::AiConfig, defaults: nugget_ai::AiConfig) {
    for (id, default) in defaults.providers {
        match config.providers.get_mut(&id) {
            Some(provider) => {
                let placeholder = provider.model.trim().is_empty()
                    || provider.model.eq_ignore_ascii_case("MODEL_ID");
                if placeholder {
                    provider.model = default.model;
                }
            }
            None => {
                config.providers.insert(id, default);
            }
        }
    }
}

pub fn save_ai_config(config: &nugget_ai::AiConfig) {
    let _ = std::fs::write(ai_config_path(), config.to_toml());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(model: &str) -> nugget_ai::AiConfig {
        let text = format!(
            "[providers.deepseek]\nkind = \"open_ai_compatible\"\nname = \"DeepSeek\"\nmodel = \"{model}\"\nkey_name = \"deepseek\"\n"
        );
        nugget_ai::AiConfig::from_toml(&text).unwrap()
    }

    #[test]
    fn placeholder_models_get_the_current_default() {
        let mut config = config_with("MODEL_ID");
        merge_defaults(&mut config, nugget_ai::AiConfig::example());
        assert_eq!(config.providers["deepseek"].model, "deepseek-v4-pro");
    }

    #[test]
    fn chosen_models_are_not_overwritten() {
        let mut config = config_with("my-custom-model");
        merge_defaults(&mut config, nugget_ai::AiConfig::example());
        assert_eq!(config.providers["deepseek"].model, "my-custom-model");
    }

    #[test]
    fn missing_providers_are_added() {
        let mut config = config_with("deepseek-v4-pro");
        merge_defaults(&mut config, nugget_ai::AiConfig::example());
        assert!(config.providers.contains_key("elevenlabs"));
        assert!(config.providers.contains_key("gemini_voice"));
    }
}
