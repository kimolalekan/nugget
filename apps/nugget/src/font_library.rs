//! Downloaded Google Fonts: the local font library, the daily catalogue cache,
//! and the copies a book carries in its own `fonts/` folder.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use gpui::App;
use nugget_core::{
    CATALOGUE_URL, Catalogue, CatalogueFont, FONT_MANIFEST, FONTS_DIR, FontFiles, FontRole,
    FontStyle, Project, family_slug, role_family,
};

use crate::settings::Typography;

pub const OFFLINE_MESSAGE: &str = "Connect to the internet to browse fonts";

const CACHE_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

static LOADED_FAMILIES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

/// `~/Library/Application Support/Nugget/fonts`.
pub fn library_dir() -> PathBuf {
    crate::paths::config_dir().join("fonts")
}

/// `~/Library/Caches/Nugget/fonts/catalogue.json`.
pub fn catalogue_cache_path() -> PathBuf {
    crate::paths::cache_dir()
        .join("fonts")
        .join("catalogue.json")
}

#[derive(Clone, Debug)]
pub struct LibraryFont {
    pub meta: CatalogueFont,
    pub dir: PathBuf,
}

impl LibraryFont {
    pub fn file_path(&self, style: FontStyle) -> Option<PathBuf> {
        self.meta
            .files
            .get(style)
            .and_then(|name| safe_join(&self.dir, name))
    }
}

fn safe_join(dir: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::RootDir))
    {
        return None;
    }
    Some(dir.join(path))
}

/// Every family in the app's font library, sorted by name.
pub fn installed() -> Vec<LibraryFont> {
    let dir = library_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut fonts = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let dir_path = entry.path();
        let Ok(text) = std::fs::read_to_string(dir_path.join("meta.json")) else {
            continue;
        };
        let Ok(catalogue) = Catalogue::from_json(&text) else {
            continue;
        };
        if let Some(meta) = catalogue.fonts.into_iter().next() {
            fonts.push(LibraryFont {
                meta,
                dir: dir_path,
            });
        }
    }
    fonts.sort_by(|a, b| {
        a.meta
            .family
            .to_lowercase()
            .cmp(&b.meta.family.to_lowercase())
    });
    fonts
}

pub fn installed_families() -> Vec<String> {
    installed()
        .into_iter()
        .map(|font| font.meta.family)
        .collect()
}

/// Library fonts that can fill `role`, sorted by name.
pub fn for_role(role: FontRole) -> Vec<LibraryFont> {
    installed()
        .into_iter()
        .filter(|font| font.meta.available_for(role))
        .collect()
}

fn family_loaded(family: &str) -> bool {
    LOADED_FAMILIES
        .lock()
        .map(|set| set.contains(&family.to_lowercase()))
        .unwrap_or(false)
}

pub fn mark_family_loaded(family: &str) {
    if let Ok(mut set) = LOADED_FAMILIES.lock() {
        set.insert(family.to_lowercase());
    }
}

/// Registers the downloaded font library with GPUI at startup.
pub fn load_into_gpui(cx: &mut App) {
    let mut batch: Vec<Cow<'static, [u8]>> = Vec::new();
    for font in installed() {
        if family_loaded(&font.meta.family) {
            continue;
        }
        let mut any = false;
        for style in FontStyle::ALL {
            if let Some(path) = font.file_path(style)
                && let Ok(bytes) = std::fs::read(path)
            {
                batch.push(Cow::Owned(bytes));
                any = true;
            }
        }
        if any {
            mark_family_loaded(&font.meta.family);
        }
    }
    if !batch.is_empty()
        && let Err(err) = cx.text_system().add_fonts(batch)
    {
        tracing::error!("couldn't load downloaded fonts: {err}");
    }
}

/// Registers the font files a book carries with GPUI.
pub fn load_project_fonts(cx: &mut App, root: &Path) {
    let manifest = root.join(FONT_MANIFEST);
    let Ok(text) = std::fs::read_to_string(manifest) else {
        return;
    };
    let Ok(catalogue) = Catalogue::from_json(&text) else {
        return;
    };
    let fonts_dir = root.join(FONTS_DIR);
    let mut batch: Vec<Cow<'static, [u8]>> = Vec::new();
    for font in catalogue.fonts {
        if family_loaded(&font.family) {
            continue;
        }
        let mut any = false;
        for style in FontStyle::ALL {
            let Some(relative) = font.files.get(style) else {
                continue;
            };
            let Some(path) = safe_join(&fonts_dir, relative) else {
                continue;
            };
            if let Ok(bytes) = std::fs::read(path) {
                batch.push(Cow::Owned(bytes));
                any = true;
            }
        }
        if any {
            mark_family_loaded(&font.family);
        }
    }
    if !batch.is_empty()
        && let Err(err) = cx.text_system().add_fonts(batch)
    {
        tracing::error!("couldn't load project fonts: {err}");
    }
}

/// Reads the catalogue, refreshing it at most once a day. Falls back to the
/// cached copy when the network is unavailable.
pub fn load_catalogue() -> Option<Catalogue> {
    let cache = catalogue_cache_path();
    if cache_fresh(&cache)
        && let Some(catalogue) = read_catalogue(&cache)
    {
        return Some(catalogue);
    }
    match fetch_catalogue() {
        Ok(catalogue) => {
            write_catalogue_cache(&catalogue);
            Some(catalogue)
        }
        Err(_) => read_catalogue(&cache),
    }
}

fn cache_fresh(path: &Path) -> bool {
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < CACHE_MAX_AGE)
}

fn read_catalogue(path: &Path) -> Option<Catalogue> {
    let text = std::fs::read_to_string(path).ok()?;
    Catalogue::from_json(&text).ok()
}

fn write_catalogue_cache(catalogue: &Catalogue) {
    let path = catalogue_cache_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = catalogue.to_json_pretty() {
        let _ = std::fs::write(path, text);
    }
}

fn fetch_catalogue() -> Result<Catalogue, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("Nugget")
        .build()
        .map_err(|err| err.to_string())?;
    let response = client
        .get(CATALOGUE_URL)
        .send()
        .map_err(|err| err.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let text = response
        .text()
        .map_err(|err| err.without_url().to_string())?;
    Catalogue::from_json(&text).map_err(|err| err.to_string())
}

/// Downloads every available style file for a family.
pub fn download_family(entry: &CatalogueFont) -> Result<Vec<(FontStyle, Vec<u8>)>, String> {
    if entry.files.is_empty() {
        return Err("no font files".into());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .user_agent("Nugget")
        .build()
        .map_err(|err| err.to_string())?;
    let mut downloaded = Vec::new();
    for (style, url) in entry.files.iter() {
        let response = client
            .get(url)
            .send()
            .map_err(|err| err.without_url().to_string())?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status().as_u16()));
        }
        let bytes = response
            .bytes()
            .map_err(|err| err.without_url().to_string())?;
        if bytes.is_empty() {
            return Err("empty font file".into());
        }
        downloaded.push((style, bytes.to_vec()));
    }
    Ok(downloaded)
}

/// Saves a downloaded family into the library. Nothing is written unless every
/// file has already arrived, and the folder appears atomically.
pub fn install_library_font(
    entry: &CatalogueFont,
    downloaded: Vec<(FontStyle, Vec<u8>)>,
) -> Result<(LibraryFont, Vec<Vec<u8>>), String> {
    let slug = family_slug(&entry.family);
    let target = library_dir().join(&slug);
    if target.exists() {
        return Err("already added".into());
    }
    let _ = std::fs::create_dir_all(library_dir());
    let temp = library_dir().join(format!(".tmp-{slug}-{}", nugget_core::Ulid::generate()));
    std::fs::create_dir_all(&temp).map_err(|err| err.to_string())?;

    let mut meta = entry.clone();
    meta.files = FontFiles::default();
    let mut bytes_out = Vec::new();
    let result = (|| -> Result<(), String> {
        for (style, bytes) in downloaded {
            let name = format!("{}.ttf", style.key());
            std::fs::write(temp.join(&name), &bytes).map_err(|err| err.to_string())?;
            meta.files.insert(style, name);
            bytes_out.push(bytes);
        }
        meta.styles = meta.files.styles();
        let catalogue = Catalogue {
            version: 1,
            fonts: vec![meta.clone()],
        };
        let json = catalogue.to_json_pretty().map_err(|err| err.to_string())?;
        std::fs::write(temp.join("meta.json"), json).map_err(|err| err.to_string())?;
        std::fs::rename(&temp, &target).map_err(|err| err.to_string())?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = std::fs::remove_dir_all(&temp);
        return Err(err);
    }

    Ok((LibraryFont { meta, dir: target }, bytes_out))
}

/// Whether any role in `typography` names a font from the downloaded library.
pub fn typography_uses_downloaded(typography: &Typography) -> bool {
    let families = installed_families();
    [
        &typography.title,
        &typography.subtitle,
        &typography.body,
        &typography.note,
    ]
    .into_iter()
    .any(|label| {
        let family = role_family(label);
        families
            .iter()
            .any(|installed| installed.eq_ignore_ascii_case(family))
    })
}

/// Records the book's font choices in `book.toml` and copies the downloaded
/// files it uses into its own `fonts/` folder.
pub fn sync_project_fonts(project: &mut Project, typography: &Typography) -> Result<(), String> {
    project.book.typography = Some(nugget_core::BookTypography {
        title: typography.title.clone(),
        subtitle: typography.subtitle.clone(),
        body: typography.body.clone(),
        note: typography.note.clone(),
    });

    let roles = [
        role_family(&typography.title),
        role_family(&typography.subtitle),
        role_family(&typography.body),
        role_family(&typography.note),
    ];
    let mut seen = BTreeSet::new();
    let mut families = Vec::new();
    for family in roles {
        let key = family.to_lowercase();
        if !family.is_empty() && seen.insert(key) {
            families.push(family.to_string());
        }
    }

    let library = installed();
    let fonts_dir = project.root().join(FONTS_DIR);
    let mut entries = Vec::new();
    for family in families {
        let Some(lib) = library
            .iter()
            .find(|lib| lib.meta.family.eq_ignore_ascii_case(&family))
        else {
            continue;
        };
        let mut entry = CatalogueFont {
            family: lib.meta.family.clone(),
            category: lib.meta.category,
            license: lib.meta.license,
            styles: Vec::new(),
            files: FontFiles::default(),
        };
        for style in FontStyle::ALL {
            let Some(source) = lib.file_path(style) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&source) else {
                continue;
            };
            let name = format!("{}-{}.ttf", family_slug(&lib.meta.family), style.key());
            if let Some(parent) = fonts_dir.join(&name).parent() {
                std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            }
            std::fs::write(fonts_dir.join(&name), bytes).map_err(|err| err.to_string())?;
            entry.files.insert(style, name);
        }
        if !entry.files.is_empty() {
            entry.styles = entry.files.styles();
            entries.push(entry);
        }
    }

    let manifest = Catalogue {
        version: 1,
        fonts: entries,
    };
    let json = manifest.to_json_pretty().map_err(|err| err.to_string())?;
    let manifest_path = project.root().join(FONT_MANIFEST);
    nugget_core::write_atomic(&manifest_path, json.as_bytes()).map_err(|err| err.to_string())?;
    project.save().map_err(|err| err.to_string())?;
    Ok(())
}
