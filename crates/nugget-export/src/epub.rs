//! EPUB 3 export: one XHTML file per chapter, a contents page and metadata.

use epub_builder::{EpubBuilder, EpubContent, EpubVersion, ReferenceType, ZipLibrary};
use nugget_core::{family_slug, role_family};
use nugget_doc::convert::{blocks_to_html, escape_html};

use crate::error::ExportError;
use crate::manuscript::{Manuscript, SectionKind};

fn css_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn family_stack(family: Option<&str>, fallback: &str) -> String {
    match family {
        Some(family) if !family.is_empty() => {
            format!("\"{}\", {fallback}", css_string(family))
        }
        _ => fallback.to_string(),
    }
}

fn stylesheet(m: &Manuscript) -> String {
    let mut out = String::new();
    for asset in &m.fonts {
        let file = format!(
            "fonts/{}-{}.ttf",
            family_slug(&asset.family),
            asset.style.key()
        );
        out.push_str(&format!(
            "@font-face {{ font-family: \"{}\"; src: url(\"{file}\"); font-weight: {}; font-style: {}; }}\n",
            css_string(&asset.family),
            asset.weight(),
            if asset.is_italic() { "italic" } else { "normal" },
        ));
    }
    let body = m.typography.as_ref().map(|typo| role_family(&typo.body));
    let title = m.typography.as_ref().map(|typo| role_family(&typo.title));
    let subtitle = m
        .typography
        .as_ref()
        .map(|typo| role_family(&typo.subtitle));
    out.push_str(&format!(
        "body {{ font-family: {}; line-height: 1.5; margin: 0 5%; }}\n\
         h1 {{ font-family: {}; text-align: center; font-weight: normal; margin: 3em 0 1.5em; page-break-before: always; }}\n\
         h2 {{ font-family: {}; text-align: center; font-style: italic; font-weight: normal; }}\n\
         p {{ margin: 0; text-indent: 1.2em; text-align: justify; }}\n\
         h1 + p, h2 + p, .scene-break + p, blockquote + p {{ text-indent: 0; }}\n\
         blockquote {{ margin: 1em 2em; font-style: italic; }}\n\
         blockquote.epigraph {{ margin-left: 30%; }}\n\
         .scene-break {{ text-align: center; margin: 1em 0; text-indent: 0; }}\n\
         .stanza {{ margin: 0 0 1em; }}\n\
         .stanza .line {{ text-indent: 0; text-align: left; white-space: pre-wrap; }}\n\
         .smallcaps {{ font-variant: small-caps; }}\n\
         .divider {{ text-align: center; margin-top: 35%; font-size: 1.6em; }}\n\
         .dedication {{ margin-top: 30%; text-align: center; font-style: italic; }}\n\
         .dedication p {{ text-indent: 0; text-align: center; }}\n\
         .copyright {{ text-indent: 0; text-align: left; font-size: 0.85em; }}\n\
         .sp-scene, .sp-character, .sp-transition, .sp-shot {{ text-transform: uppercase; text-indent: 0; }}\n\
         .sp-scene {{ margin-top: 1.5em; font-weight: bold; }}\n\
         .sp-character {{ margin: 1em 0 0 40%; }}\n\
         .sp-parenthetical {{ margin-left: 30%; text-indent: 0; }}\n\
         .sp-dialogue {{ margin: 0 20% 1em 18%; text-indent: 0; }}\n\
         .sp-transition {{ text-align: right; }}\n\
         .sp-action {{ text-indent: 0; margin-bottom: 1em; text-align: left; }}\n",
        family_stack(body, "serif"),
        family_stack(title, "serif"),
        family_stack(subtitle, "serif"),
    ));
    out
}

fn page(title: &str, lang: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{lang}\" xml:lang=\"{lang}\">\n<head><meta charset=\"UTF-8\"/><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"stylesheet.css\"/></head>\n<body>\n{body}\n</body>\n</html>\n",
        escape_html(title)
    )
}

/// Builds an EPUB 3 file. `cover` is an optional JPEG or PNG.
pub fn to_epub(m: &Manuscript, cover: Option<(&[u8], &str)>) -> Result<Vec<u8>, ExportError> {
    let err = |e: epub_builder::Error| ExportError::Epub(e.to_string());
    let zip = ZipLibrary::new().map_err(err)?;
    let mut builder = EpubBuilder::new(zip).map_err(err)?;
    builder.epub_version(EpubVersion::V30);
    builder.set_title(m.title.clone());
    if !m.author.is_empty() {
        builder.add_author(m.author.clone());
    }
    builder.add_language(if m.language.is_empty() {
        "en".to_string()
    } else {
        m.language.clone()
    });
    for asset in &m.fonts {
        let file = format!(
            "fonts/{}-{}.ttf",
            family_slug(&asset.family),
            asset.style.key()
        );
        builder
            .add_resource(file, asset.bytes.as_slice(), "font/ttf")
            .map_err(err)?;
    }
    builder.stylesheet(stylesheet(m).as_bytes()).map_err(err)?;
    if let Some((bytes, mime)) = cover {
        builder
            .add_cover_image("cover.img", bytes, mime)
            .map_err(err)?;
    }
    let lang = if m.language.is_empty() {
        "en"
    } else {
        &m.language
    };

    let mut title_body = format!("<h1>{}</h1>", escape_html(&m.title));
    if !m.subtitle.is_empty() {
        title_body.push_str(&format!("<h2>{}</h2>", escape_html(&m.subtitle)));
    }
    if !m.author.is_empty() {
        title_body.push_str(&format!(
            "<p class=\"scene-break\">{}</p>",
            escape_html(&m.author)
        ));
    }
    builder
        .add_content(
            EpubContent::new("title.xhtml", page(&m.title, lang, &title_body).as_bytes())
                .title("Title page")
                .reftype(ReferenceType::TitlePage),
        )
        .map_err(err)?;
    if !m.copyright.is_empty() {
        let body: String = m
            .copyright
            .iter()
            .map(|line| {
                if line.is_empty() {
                    "<p class=\"copyright gap\">&#160;</p>\n".to_string()
                } else {
                    format!("<p class=\"copyright\">{}</p>\n", escape_html(line))
                }
            })
            .collect();
        builder
            .add_content(
                EpubContent::new("copyright.xhtml", page("Copyright", lang, &body).as_bytes())
                    .title("Copyright")
                    .reftype(ReferenceType::Copyright),
            )
            .map_err(err)?;
    }
    if m.contents {
        builder.inline_toc();
    }

    // Chapters gather their subsections into one file.
    let mut current: Option<(String, String, i32)> = None;
    let mut files: Vec<(String, String, i32)> = Vec::new();
    for section in &m.sections {
        if section.is_untitled_matter() {
            files.extend(current.take());
            let body = format!(
                "<div class=\"dedication\">\n{}</div>",
                blocks_to_html(&section.blocks)
            );
            files.push((section.title.clone(), body, 1));
            continue;
        }
        match section.kind {
            SectionKind::Subsection => {
                let body = &mut current
                    .get_or_insert_with(|| (String::new(), String::new(), 1))
                    .1;
                if section.title.is_empty() {
                    body.push_str("<p class=\"scene-break\">&#8258;</p>\n");
                } else {
                    body.push_str(&format!("<h2>{}</h2>\n", escape_html(&section.title)));
                }
                body.push_str(&blocks_to_html(&section.blocks));
            }
            SectionKind::Divider => {
                files.extend(current.take());
                let body = format!(
                    "<p class=\"divider\">{}</p>\n{}",
                    escape_html(&section.title),
                    blocks_to_html(&section.blocks)
                );
                files.push((section.title.clone(), body, 1));
            }
            _ => {
                files.extend(current.take());
                let body = format!(
                    "<h1>{}</h1>\n{}",
                    escape_html(&section.title),
                    blocks_to_html(&section.blocks)
                );
                current = Some((section.title.clone(), body, 1));
            }
        }
    }
    files.extend(current.take());

    for (ix, (title, body, level)) in files.into_iter().enumerate() {
        let name = format!("section{:03}.xhtml", ix + 1);
        let title = if title.is_empty() {
            format!("Section {}", ix + 1)
        } else {
            title
        };
        builder
            .add_content(
                EpubContent::new(name, page(&title, lang, &body).as_bytes())
                    .title(title)
                    .level(level)
                    .reftype(ReferenceType::Text),
            )
            .map_err(err)?;
    }
    let mut out = Vec::new();
    builder.generate(&mut out).map_err(err)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::Section;
    use nugget_doc::convert::from_markdown;

    #[test]
    fn builds_an_epub() {
        let doc = from_markdown("Hello *world* & friends.\n\n* * *\n\nMore.\n").unwrap();
        let m = Manuscript {
            title: "Test".into(),
            author: "A".into(),
            language: "en".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Chapter,
                title: "One".into(),
                blocks: doc.blocks(),
            }],
            ..Default::default()
        };
        let bytes = to_epub(&m, None).unwrap();
        assert_eq!(&bytes[..2], b"PK");
    }
}
