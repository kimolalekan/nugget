//! The Google Fonts catalogue shared by the app and the build task.
//!
//! The app never calls the Google Fonts API. It reads a small JSON catalogue
//! hosted by the project (see [`CATALOGUE_URL`]) and filters it locally by
//! role. The build task (`cargo xtask fonts-catalogue`) writes that file from
//! the Google Fonts Developer API.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where the published catalogue lives (GitHub Pages for the repository).
pub const CATALOGUE_URL: &str = "https://kimolalekan.github.io/nugget/fonts.json";

/// A catalogue file: a version and the openly licensed families.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalogue {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub fonts: Vec<CatalogueFont>,
}

/// One family in the catalogue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CatalogueFont {
    pub family: String,
    #[serde(default)]
    pub category: FontCategory,
    #[serde(default)]
    pub license: FontLicense,
    #[serde(default)]
    pub styles: Vec<FontStyle>,
    #[serde(default)]
    pub files: FontFiles,
}

/// The four manuscript styles the app downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontStyle {
    Regular,
    Italic,
    Bold,
    BoldItalic,
}

impl FontStyle {
    pub const ALL: [FontStyle; 4] = [
        FontStyle::Regular,
        FontStyle::Italic,
        FontStyle::Bold,
        FontStyle::BoldItalic,
    ];

    /// The key used for the style in the catalogue and in file maps.
    pub fn key(self) -> &'static str {
        match self {
            FontStyle::Regular => "regular",
            FontStyle::Italic => "italic",
            FontStyle::Bold => "bold",
            FontStyle::BoldItalic => "bold_italic",
        }
    }

    /// Maps a Google Fonts Developer API variant key onto a style.
    pub fn from_api_variant(variant: &str) -> Option<Self> {
        match variant.to_ascii_lowercase().as_str() {
            "regular" | "400" => Some(FontStyle::Regular),
            "italic" | "400italic" => Some(FontStyle::Italic),
            "700" | "bold" => Some(FontStyle::Bold),
            "700italic" | "bolditalic" | "bold_italic" => Some(FontStyle::BoldItalic),
            _ => None,
        }
    }

    pub fn weight(self) -> u16 {
        match self {
            FontStyle::Regular | FontStyle::Italic => 400,
            FontStyle::Bold | FontStyle::BoldItalic => 700,
        }
    }

    pub fn is_italic(self) -> bool {
        matches!(self, FontStyle::Italic | FontStyle::BoldItalic)
    }

    pub fn serif_suffix(self) -> &'static str {
        match self {
            FontStyle::Regular => "Regular",
            FontStyle::Italic => "Italic",
            FontStyle::Bold => "Bold",
            FontStyle::BoldItalic => "Bold Italic",
        }
    }
}

/// Download links (or, in a font library or book manifest, local filenames)
/// for each style. A family may only have some of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FontFiles {
    #[serde(default)]
    pub regular: Option<String>,
    #[serde(default)]
    pub italic: Option<String>,
    #[serde(default)]
    pub bold: Option<String>,
    #[serde(default)]
    pub bold_italic: Option<String>,
}

impl FontFiles {
    pub fn get(&self, style: FontStyle) -> Option<&str> {
        match style {
            FontStyle::Regular => self.regular.as_deref(),
            FontStyle::Italic => self.italic.as_deref(),
            FontStyle::Bold => self.bold.as_deref(),
            FontStyle::BoldItalic => self.bold_italic.as_deref(),
        }
    }

    pub fn set(&mut self, style: FontStyle, value: Option<String>) {
        match style {
            FontStyle::Regular => self.regular = value,
            FontStyle::Italic => self.italic = value,
            FontStyle::Bold => self.bold = value,
            FontStyle::BoldItalic => self.bold_italic = value,
        }
    }

    pub fn insert(&mut self, style: FontStyle, value: impl Into<String>) {
        self.set(style, Some(value.into()));
    }

    pub fn iter(&self) -> impl Iterator<Item = (FontStyle, &str)> {
        FontStyle::ALL
            .into_iter()
            .filter_map(|style| self.get(style).map(|value| (style, value)))
    }

    pub fn styles(&self) -> Vec<FontStyle> {
        self.iter().map(|(style, _)| style).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
}

/// The broad category shown beside a family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FontCategory {
    #[default]
    #[serde(rename = "serif")]
    Serif,
    #[serde(rename = "sans-serif", alias = "sans_serif", alias = "Sans Serif")]
    SansSerif,
    #[serde(rename = "display")]
    Display,
    #[serde(rename = "monospace", alias = "mono")]
    Monospace,
    #[serde(rename = "handwriting")]
    Handwriting,
}

impl FontCategory {
    /// Reads the category from the Google Fonts Developer API.
    pub fn from_api(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "serif" => Some(FontCategory::Serif),
            "sans-serif" | "sans serif" | "sans_serif" => Some(FontCategory::SansSerif),
            "display" => Some(FontCategory::Display),
            "monospace" | "mono" => Some(FontCategory::Monospace),
            "handwriting" => Some(FontCategory::Handwriting),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FontCategory::Serif => "Serif",
            FontCategory::SansSerif => "Sans",
            FontCategory::Display => "Display",
            FontCategory::Monospace => "Mono",
            FontCategory::Handwriting => "Handwriting",
        }
    }
}

/// Open font licenses the catalogue accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FontLicense {
    #[default]
    #[serde(rename = "OFL", alias = "ofl")]
    Ofl,
    #[serde(rename = "Apache", alias = "apache")]
    Apache,
    #[serde(rename = "UFL", alias = "ufl")]
    Ufl,
}

impl FontLicense {
    /// Parses the license name from the google/fonts repository directory.
    pub fn from_metadata(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "ofl" => Some(FontLicense::Ofl),
            "apache" => Some(FontLicense::Apache),
            "ufl" => Some(FontLicense::Ufl),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FontLicense::Ofl => "OFL",
            FontLicense::Apache => "Apache",
            FontLicense::Ufl => "UFL",
        }
    }
}

/// A manuscript role the modal browses fonts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRole {
    Title,
    Subtitle,
    Body,
    Footnote,
}

impl CatalogueFont {
    /// Whether this family can fill `role`.
    pub fn available_for(&self, role: FontRole) -> bool {
        if self.category == FontCategory::Handwriting {
            return false;
        }
        let has = |style: FontStyle| self.files.get(style).is_some();
        match role {
            FontRole::Title => matches!(
                self.category,
                FontCategory::Serif | FontCategory::SansSerif | FontCategory::Display
            ),
            FontRole::Subtitle => has(FontStyle::Italic),
            FontRole::Body | FontRole::Footnote => {
                matches!(self.category, FontCategory::Serif | FontCategory::SansSerif)
                    && FontStyle::ALL.into_iter().all(has)
            }
        }
    }

    /// Case-insensitive substring search on the family name.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty() || self.family.to_lowercase().contains(&query)
    }

    /// The family's page on Google Fonts.
    pub fn preview_url(&self) -> String {
        preview_url_for(&self.family)
    }

    /// Styles this entry can download, in regular → bold-italic order.
    pub fn available_styles(&self) -> Vec<FontStyle> {
        self.files.styles()
    }
}

impl Catalogue {
    /// Parses either the versioned object or a bare array of families.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let trimmed = text.trim_start();
        if trimmed.starts_with('[') {
            let fonts: Vec<CatalogueFont> = serde_json::from_str(trimmed)?;
            Ok(Self { version: 1, fonts })
        } else {
            serde_json::from_str(trimmed)
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Families offered for `role`, sorted by name.
    pub fn for_role(&self, role: FontRole) -> Vec<&CatalogueFont> {
        let mut fonts: Vec<&CatalogueFont> = self
            .fonts
            .iter()
            .filter(|font| font.available_for(role))
            .collect();
        fonts.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));
        fonts
    }

    pub fn find(&self, family: &str) -> Option<&CatalogueFont> {
        self.fonts
            .iter()
            .find(|font| font.family.eq_ignore_ascii_case(family))
    }
}

/// Maps a friendly role label (`"Source Serif 4 Display"`, `"Noto Sans Italic"`)
/// onto the family name installed in the font set.
pub fn role_family(label: &str) -> &str {
    match label {
        "Source Serif 4 Display" | "Source Serif 4 Italic" | "Source Serif 4 Caption" => {
            "Source Serif 4"
        }
        "Source Sans 3 Medium" => "Source Sans 3",
        "Literata (small optical size)" => "Literata",
        "EB Garamond Italic" => "EB Garamond",
        "Literata Italic" => "Literata",
        "Lora Italic" => "Lora",
        "Crimson Pro Italic" => "Crimson Pro",
        other => {
            if let Some(base) = other.strip_suffix(" Italic") {
                base
            } else if let Some(base) = other.strip_suffix(" Medium") {
                base
            } else if let Some(base) = other.strip_suffix(" (small optical size)") {
                base
            } else {
                other
            }
        }
    }
}

/// A stable directory/file slug for a family name.
pub fn family_slug(family: &str) -> String {
    let slug: String = family
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if slug.is_empty() { "font".into() } else { slug }
}

/// The Google Fonts specimen URL for a family.
pub fn preview_url_for(family: &str) -> String {
    let mut encoded = String::new();
    for byte in family.bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("https://fonts.google.com/specimen/{encoded}")
}

/// Rejects variable-font URLs and non-TTF links from the Developer API.
pub fn is_static_ttf_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    path.ends_with(".ttf")
        && !lower.contains("variablefont")
        && !lower.contains('[')
        && !lower.contains("%5b")
        && !lower.contains("%5d")
        && !lower.contains(']')
}

/// Builds a font map from style keys (used by tests and small tools).
pub fn files_from_map(map: BTreeMap<String, String>) -> FontFiles {
    let mut files = FontFiles::default();
    for (variant, url) in map {
        if let Some(style) = FontStyle::from_api_variant(&variant) {
            files.insert(style, url);
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(family: &str, category: FontCategory, styles: &[FontStyle]) -> CatalogueFont {
        let mut files = FontFiles::default();
        for style in styles {
            files.insert(*style, format!("{family}-{}.ttf", style.key()));
        }
        CatalogueFont {
            family: family.into(),
            category,
            license: FontLicense::Ofl,
            styles: files.styles(),
            files,
        }
    }

    #[test]
    fn role_filters_follow_the_rules() {
        let sans_all = font(
            "Noto Sans",
            FontCategory::SansSerif,
            &FontStyle::ALL.to_vec(),
        );
        let serif_regular = font("Noto Serif", FontCategory::Serif, &[FontStyle::Regular]);
        let display_regular = font(
            "DM Serif Display",
            FontCategory::Display,
            &[FontStyle::Regular],
        );
        let hand = font(
            "Caveat",
            FontCategory::Handwriting,
            &FontStyle::ALL.to_vec(),
        );
        let mono = font(
            "Roboto Mono",
            FontCategory::Monospace,
            &FontStyle::ALL.to_vec(),
        );

        assert!(sans_all.available_for(FontRole::Title));
        assert!(sans_all.available_for(FontRole::Subtitle));
        assert!(sans_all.available_for(FontRole::Body));
        assert!(sans_all.available_for(FontRole::Footnote));

        assert!(serif_regular.available_for(FontRole::Title));
        assert!(!serif_regular.available_for(FontRole::Subtitle));
        assert!(!serif_regular.available_for(FontRole::Body));

        assert!(display_regular.available_for(FontRole::Title));
        assert!(!display_regular.available_for(FontRole::Body));

        assert!(mono.available_for(FontRole::Subtitle));
        assert!(!mono.available_for(FontRole::Body));

        for role in [
            FontRole::Title,
            FontRole::Subtitle,
            FontRole::Body,
            FontRole::Footnote,
        ] {
            assert!(!hand.available_for(role));
        }
    }

    #[test]
    fn parses_both_catalogue_shapes_and_filters_when_written() {
        let catalogue = Catalogue {
            version: 1,
            fonts: vec![
                font("Arial", FontCategory::SansSerif, &FontStyle::ALL.to_vec()),
                font(
                    "Noto Sans",
                    FontCategory::SansSerif,
                    &FontStyle::ALL.to_vec(),
                ),
                font(
                    "Caveat",
                    FontCategory::Handwriting,
                    &FontStyle::ALL.to_vec(),
                ),
            ],
        };
        let json = catalogue.to_json_pretty().unwrap();
        let parsed = Catalogue::from_json(&json).unwrap();
        assert_eq!(parsed.fonts.len(), 3);
        let body: Vec<String> = parsed
            .for_role(FontRole::Body)
            .into_iter()
            .map(|f| f.family.clone())
            .collect();
        assert_eq!(body, vec!["Arial", "Noto Sans"]);

        let bare = Catalogue::from_json(r#"[{"family":"Literata","category":"serif"}]"#).unwrap();
        assert_eq!(bare.fonts[0].family, "Literata");

        let mut catalogue = parsed;
        catalogue.fonts.retain(|f| f.family == "Noto Sans");
        let search = catalogue.for_role(FontRole::Body);
        assert!(search[0].matches("noto"));
        assert!(!search[0].matches("caveat"));
    }

    #[test]
    fn maps_api_variants_and_rejects_variable_urls() {
        assert_eq!(
            FontStyle::from_api_variant("regular"),
            Some(FontStyle::Regular)
        );
        assert_eq!(
            FontStyle::from_api_variant("italic"),
            Some(FontStyle::Italic)
        );
        assert_eq!(FontStyle::from_api_variant("700"), Some(FontStyle::Bold));
        assert_eq!(
            FontStyle::from_api_variant("700italic"),
            Some(FontStyle::BoldItalic)
        );
        assert_eq!(FontStyle::from_api_variant("300"), None);

        assert!(is_static_ttf_url(
            "https://fonts.gstatic.com/s/notosans/v1/a.ttf"
        ));
        assert!(!is_static_ttf_url(
            "https://fonts.gstatic.com/s/roboflex/v1/RobotoFlex[wght].ttf"
        ));
        assert!(!is_static_ttf_url(
            "https://fonts.gstatic.com/s/roboflex/v1/RobotoFlex-VariableFont_wght.ttf"
        ));
        assert!(!is_static_ttf_url(
            "https://fonts.gstatic.com/s/notosans/v1/a.woff2"
        ));
    }

    #[test]
    fn maps_role_labels_to_families() {
        assert_eq!(role_family("Source Serif 4 Display"), "Source Serif 4");
        assert_eq!(role_family("Literata (small optical size)"), "Literata");
        assert_eq!(role_family("Noto Sans Italic"), "Noto Sans");
        assert_eq!(role_family("Noto Sans"), "Noto Sans");
    }

    #[test]
    fn builds_preview_urls_and_slugs() {
        assert_eq!(
            preview_url_for("Noto Sans"),
            "https://fonts.google.com/specimen/Noto%20Sans"
        );
        assert_eq!(family_slug("Noto Sans"), "notosans");
        assert_eq!(family_slug("Source Serif 4"), "sourceserif4");
    }
}
