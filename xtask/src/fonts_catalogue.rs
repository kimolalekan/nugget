//! Builds the Google Fonts catalogue published to GitHub Pages.
//!
//! The app never holds an API key. This task runs locally or in CI, reads
//! `GOOGLE_FONTS_API_KEY` from the environment (or `.env` at the repository
//! root), and writes only openly licensed, non-handwriting families with
//! static TTF links for the four manuscript styles.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use nugget_core::{
    Catalogue, CatalogueFont, FontCategory, FontFiles, FontLicense, FontStyle, family_slug,
    is_static_ttf_url,
};

const FONTS_API: &str = "https://www.googleapis.com/webfonts/v1/webfonts?sort=alpha";
const FONT_REPO_TREE: &str = "https://api.github.com/repos/google/fonts/git/trees/main?recursive=1";
const KEY_NAME: &str = "GOOGLE_FONTS_API_KEY";

pub fn build(root: &Path, out: &Path) -> Result<()> {
    let key = api_key(root)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("nugget-fonts-catalogue")
        .build()
        .context("creating HTTP client")?;

    // The license is not in the Developer API response; the google/fonts
    // repository keeps families under `ofl/`, `apache/` and `ufl/`.
    let licenses = fetch_licenses(&client)?;

    let response = client
        .get(FONTS_API)
        .header("x-goog-api-key", key)
        .send()
        .map_err(|err| {
            anyhow::anyhow!("couldn't reach the Google Fonts API: {}", err.without_url())
        })?;
    if !response.status().is_success() {
        bail!(
            "the Google Fonts API returned HTTP {} (check {KEY_NAME})",
            response.status().as_u16()
        );
    }
    let body: serde_json::Value = response
        .json()
        .map_err(|err| anyhow::anyhow!("couldn't read the Google Fonts API response: {err}"))?;
    let items = body
        .get("items")
        .and_then(|value| value.as_array())
        .context("the Google Fonts API response had no items")?;

    let mut fonts = Vec::new();
    for item in items {
        let Some(family) = item.get("family").and_then(|value| value.as_str()) else {
            continue;
        };
        let Some(category) = item
            .get("category")
            .and_then(|value| value.as_str())
            .and_then(FontCategory::from_api)
        else {
            continue;
        };
        if category == FontCategory::Handwriting {
            continue;
        }
        let Some(license) = licenses.get(&family_slug(family)).copied() else {
            continue;
        };
        let files = files_from_api(item.get("files"));
        if files.is_empty() {
            continue;
        }
        let styles = files.styles();
        fonts.push(CatalogueFont {
            family: family.to_string(),
            category,
            license,
            styles,
            files,
        });
    }
    fonts.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));

    let catalogue = Catalogue { version: 1, fonts };
    let json = catalogue.to_json_pretty()?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(out, &json).with_context(|| format!("writing {}", out.display()))?;
    // Local development: keep the app's on-disk cache in step so the modal
    // works before the hosted copy has been published.
    if let Some(cache) = local_cache_path() {
        if let Some(parent) = cache.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&cache, &json);
    }
    println!(
        "Wrote {} openly licensed fonts to {}",
        catalogue.fonts.len(),
        out.display()
    );
    Ok(())
}

fn local_cache_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            std::path::PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("Nugget")
                .join("fonts")
                .join("catalogue.json"),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".cache"))
            })?;
        Some(base.join("nugget").join("fonts").join("catalogue.json"))
    }
}

fn files_from_api(files: Option<&serde_json::Value>) -> FontFiles {
    let mut result = FontFiles::default();
    let Some(object) = files.and_then(|value| value.as_object()) else {
        return result;
    };
    for (variant, value) in object {
        let Some(url) = value.as_str() else {
            continue;
        };
        if !is_static_ttf_url(url) {
            continue;
        }
        if let Some(style) = FontStyle::from_api_variant(variant) {
            result.insert(style, url);
        }
    }
    result
}

fn fetch_licenses(client: &reqwest::blocking::Client) -> Result<HashMap<String, FontLicense>> {
    let mut request = client
        .get(FONT_REPO_TREE)
        .header("User-Agent", "nugget-fonts-catalogue");
    if let Some(token) = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request
        .send()
        .map_err(|err| anyhow::anyhow!("couldn't read font licenses: {}", err.without_url()))?;
    if !response.status().is_success() {
        bail!(
            "reading font licenses returned HTTP {}",
            response.status().as_u16()
        );
    }
    let body: serde_json::Value = response
        .json()
        .map_err(|err| anyhow::anyhow!("couldn't parse the google/fonts tree: {err}"))?;
    let tree = body
        .get("tree")
        .and_then(|value| value.as_array())
        .context("the google/fonts tree response had no entries")?;
    let mut licenses = HashMap::new();
    for entry in tree {
        let Some(path) = entry.get("path").and_then(|value| value.as_str()) else {
            continue;
        };
        let mut parts = path.split('/');
        let Some(dir) = parts.next() else { continue };
        let Some(license) = FontLicense::from_metadata(dir) else {
            continue;
        };
        let Some(folder) = parts.next() else { continue };
        if !folder.is_empty() {
            licenses.entry(folder.to_string()).or_insert(license);
        }
    }
    Ok(licenses)
}

/// Reads the key from the environment, falling back to `.env` at `root`.
fn api_key(root: &Path) -> Result<String> {
    if let Some(value) = std::env::var(KEY_NAME)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        return Ok(value);
    }
    let path = root.join(".env");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Some(value) = read_env(&text, KEY_NAME)
    {
        return Ok(value);
    }
    bail!("{KEY_NAME} is not set. Add it to the environment or to .env at the repository root.");
}

fn read_env(text: &str, name: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        let value = value.trim();
        let value = if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_env_files_without_exposing_other_keys() {
        let text = "# comment\nOTHER=one\nGOOGLE_FONTS_API_KEY=\"secret-value\"\n";
        assert_eq!(read_env(text, KEY_NAME).as_deref(), Some("secret-value"));
        assert_eq!(read_env("GOOGLE_FONTS_API_KEY=\n", KEY_NAME), None);
        assert_eq!(
            read_env("GOOGLE_FONTS_API_KEY=plain", KEY_NAME).as_deref(),
            Some("plain")
        );
    }

    #[test]
    fn builds_files_from_static_api_variants() {
        let value = serde_json::json!({
            "regular": "https://fonts.gstatic.com/s/notosans/v1/regular.ttf",
            "italic": "https://fonts.gstatic.com/s/notosans/v1/italic.ttf",
            "700": "https://fonts.gstatic.com/s/notosans/v1/bold.ttf",
            "700italic": "https://fonts.gstatic.com/s/notosans/v1/bolditalic.ttf",
            "800": "https://fonts.gstatic.com/s/notosans/v1/extrabold.ttf",
            "variable": "https://fonts.gstatic.com/s/notosans/v1/NotoSans[wght].ttf"
        });
        let files = files_from_api(Some(&value));
        assert_eq!(files.styles(), FontStyle::ALL.to_vec());
        assert_eq!(
            files.bold,
            Some("https://fonts.gstatic.com/s/notosans/v1/bold.ttf".into())
        );
    }
}
