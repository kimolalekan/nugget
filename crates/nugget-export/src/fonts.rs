//! Font files a book carries with it.

use std::path::Path;

use nugget_core::{Catalogue, FontStyle};

/// One font face carried by a book.
#[derive(Clone, Debug)]
pub struct FontAsset {
    pub family: String,
    pub style: FontStyle,
    pub bytes: Vec<u8>,
}

impl FontAsset {
    pub fn weight(&self) -> u16 {
        self.style.weight()
    }

    pub fn is_italic(&self) -> bool {
        self.style.is_italic()
    }
}

/// Loads the font faces listed in a project's `fonts/manifest.json`.
pub fn load_project_fonts(root: &Path) -> Vec<FontAsset> {
    let manifest = root.join(nugget_core::FONT_MANIFEST);
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return Vec::new();
    };
    let Ok(catalogue) = Catalogue::from_json(&text) else {
        return Vec::new();
    };
    let fonts_dir = root.join(nugget_core::FONTS_DIR);
    let mut assets = Vec::new();
    for font in catalogue.fonts {
        for (style, file) in font.files.iter() {
            let path = safe_join(&fonts_dir, file);
            let Some(path) = path else { continue };
            if let Ok(bytes) = std::fs::read(&path) {
                assets.push(FontAsset {
                    family: font.family.clone(),
                    style,
                    bytes,
                });
            }
        }
    }
    assets
}

fn safe_join(dir: &Path, relative: &str) -> Option<std::path::PathBuf> {
    let mut path = std::path::PathBuf::from(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return None;
    }
    path = dir.join(path);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    use nugget_core::{
        BookTypography, Catalogue, CatalogueFont, FontCategory, FontFiles, FontLicense, FontStyle,
    };
    use nugget_doc::convert::from_markdown;

    use crate::manuscript::{Manuscript, Section, SectionKind};

    fn app_font(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/nugget/assets/fonts")
            .join(name)
    }

    #[test]
    fn carries_fonts_into_epub_and_pdf() {
        let root =
            std::env::temp_dir().join(format!("nugget-fonts-{}", nugget_core::Ulid::generate()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("fonts")).unwrap();
        let mut files = FontFiles::default();
        for (style, source, target) in [
            (
                FontStyle::Regular,
                "Literata-Regular.ttf",
                "literata-regular.ttf",
            ),
            (
                FontStyle::Italic,
                "Literata-Italic.ttf",
                "literata-italic.ttf",
            ),
            (FontStyle::Bold, "Literata-Bold.ttf", "literata-bold.ttf"),
            (
                FontStyle::BoldItalic,
                "Literata-BoldItalic.ttf",
                "literata-bold_italic.ttf",
            ),
        ] {
            fs::copy(app_font(source), root.join("fonts").join(target)).unwrap();
            files.insert(style, target);
        }
        let entry = CatalogueFont {
            family: "Literata".into(),
            category: FontCategory::Serif,
            license: FontLicense::Ofl,
            styles: files.styles(),
            files,
        };
        let manifest = Catalogue {
            version: 1,
            fonts: vec![entry],
        };
        fs::write(
            root.join(nugget_core::FONT_MANIFEST),
            manifest.to_json_pretty().unwrap(),
        )
        .unwrap();

        let assets = load_project_fonts(&root);
        assert_eq!(assets.len(), 4);
        assert_eq!(assets[0].family, "Literata");

        let doc = from_markdown("Hello world.\n").unwrap();
        let manuscript = Manuscript {
            title: "Fonts".into(),
            author: "A".into(),
            language: "en".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Chapter,
                title: "One".into(),
                blocks: doc.blocks(),
            }],
            typography: Some(BookTypography {
                title: "Literata".into(),
                subtitle: "Literata Italic".into(),
                body: "Literata".into(),
                note: "Literata".into(),
            }),
            fonts: assets,
            ..Default::default()
        };

        let epub = crate::to_epub(&manuscript, None).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(epub)).unwrap();
        assert!(archive.by_name("OEBPS/fonts/literata-regular.ttf").is_ok());
        let mut css = String::new();
        use std::io::Read as _;
        archive
            .by_name("OEBPS/stylesheet.css")
            .unwrap()
            .read_to_string(&mut css)
            .unwrap();
        assert!(css.contains("@font-face"));
        assert!(css.contains("\"Literata\""));

        let pdf = crate::to_pdf(&manuscript, &crate::PdfOptions::default()).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("Literata"));
        let _ = fs::remove_dir_all(&root);
    }
}
