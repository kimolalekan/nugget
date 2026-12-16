//! DOCX export for editors and publishers.

use docx_rs::{
    AlignmentType, BreakType, Docx, LineSpacing, Paragraph, Run, RunFonts, Style, StyleType,
};
use nugget_core::role_family;
use nugget_doc::{Block, BlockKind, LINE_BREAK};

use crate::error::ExportError;
use crate::manuscript::{Manuscript, SectionKind};

fn run_fonts(family: Option<&str>) -> Option<RunFonts> {
    family
        .filter(|name| !name.is_empty())
        .map(|name| RunFonts::new().ascii(name).hi_ansi(name))
}

fn apply_font(style: Style, family: Option<&str>) -> Style {
    match run_fonts(family) {
        Some(fonts) => style.fonts(fonts),
        None => style,
    }
}

fn styles(doc: Docx, typography: Option<&nugget_core::BookTypography>) -> Docx {
    let body_family = typography.map(|t| role_family(&t.body));
    let title_family = typography.map(|t| role_family(&t.title));
    let subtitle_family = typography.map(|t| role_family(&t.subtitle));
    let body = apply_font(
        Style::new("Body", StyleType::Paragraph)
            .name("Body Text")
            .size(24)
            .line_spacing(LineSpacing::new().after(120).line(360)),
        body_family,
    );
    let mut doc = doc
        .add_style(body)
        .add_style(apply_font(
            Style::new("Title", StyleType::Paragraph)
                .name("Title")
                .size(52)
                .bold(),
            title_family,
        ))
        .add_style(apply_font(
            Style::new("Subtitle", StyleType::Paragraph)
                .name("Subtitle")
                .size(30)
                .italic(),
            subtitle_family,
        ))
        .add_style(apply_font(
            Style::new("Heading1", StyleType::Paragraph)
                .name("Heading 1")
                .size(36),
            title_family,
        ))
        .add_style(apply_font(
            Style::new("Heading2", StyleType::Paragraph)
                .name("Heading 2")
                .size(28)
                .italic(),
            subtitle_family,
        ))
        .add_style(apply_font(
            Style::new("Heading3", StyleType::Paragraph)
                .name("Heading 3")
                .size(24)
                .bold(),
            body_family,
        ))
        .add_style(apply_font(
            Style::new("Quote", StyleType::Paragraph)
                .name("Quote")
                .size(24)
                .italic(),
            body_family,
        ))
        .add_style(apply_font(
            Style::new("Poem", StyleType::Paragraph)
                .name("Poem Line")
                .size(24),
            body_family,
        ));
    if let Some(fonts) = run_fonts(body_family) {
        doc = doc.default_fonts(fonts);
    }
    doc
}

/// Builds a DOCX file.
pub fn to_docx(m: &Manuscript) -> Result<Vec<u8>, ExportError> {
    let typography = if m.screenplay.is_some() {
        None
    } else {
        m.typography.as_ref()
    };
    let mut doc = styles(Docx::new(), typography);
    doc = doc.add_paragraph(
        Paragraph::new()
            .style("Title")
            .align(AlignmentType::Center)
            .add_run(Run::new().add_text(&m.title)),
    );
    if !m.subtitle.is_empty() {
        doc = doc.add_paragraph(
            Paragraph::new()
                .style("Subtitle")
                .align(AlignmentType::Center)
                .add_run(Run::new().add_text(&m.subtitle)),
        );
    }
    if !m.author.is_empty() {
        doc = doc.add_paragraph(
            Paragraph::new()
                .align(AlignmentType::Center)
                .add_run(Run::new().add_text(&m.author)),
        );
    }
    if !m.copyright.is_empty() {
        doc = doc.add_paragraph(Paragraph::new().add_run(Run::new().add_break(BreakType::Page)));
        for line in &m.copyright {
            doc = doc.add_paragraph(
                Paragraph::new()
                    .style("Body")
                    .add_run(Run::new().add_text(line)),
            );
        }
    }
    for section in &m.sections {
        if section.is_untitled_matter() {
            doc =
                doc.add_paragraph(Paragraph::new().add_run(Run::new().add_break(BreakType::Page)));
            for block in &section.blocks {
                doc = doc.add_paragraph(block_paragraph(block).align(AlignmentType::Center));
            }
            continue;
        }
        match section.kind {
            SectionKind::Subsection => {
                let text = if section.title.is_empty() {
                    "⁂".to_string()
                } else {
                    section.title.clone()
                };
                doc = doc.add_paragraph(
                    Paragraph::new()
                        .style("Heading2")
                        .align(AlignmentType::Center)
                        .add_run(Run::new().add_text(text)),
                );
            }
            _ => {
                doc = doc
                    .add_paragraph(Paragraph::new().add_run(Run::new().add_break(BreakType::Page)));
                doc = doc.add_paragraph(
                    Paragraph::new()
                        .style("Heading1")
                        .align(AlignmentType::Center)
                        .add_run(Run::new().add_text(&section.title)),
                );
            }
        }
        for block in &section.blocks {
            doc = doc.add_paragraph(block_paragraph(block));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    doc.build()
        .pack(&mut out)
        .map_err(|e| ExportError::Docx(e.to_string()))?;
    Ok(out.into_inner())
}

fn block_paragraph(block: &Block) -> Paragraph {
    let (style, prefix, align) = match block.kind {
        BlockKind::Heading1 => ("Heading2", String::new(), AlignmentType::Left),
        BlockKind::Heading2 | BlockKind::Heading3 => {
            ("Heading3", String::new(), AlignmentType::Left)
        }
        BlockKind::Quote | BlockKind::Epigraph => ("Quote", String::new(), AlignmentType::Left),
        BlockKind::Bullet => (
            "Body",
            format!("{}• ", "    ".repeat(block.indent as usize)),
            AlignmentType::Left,
        ),
        BlockKind::Ordered => (
            "Body",
            format!("{}– ", "    ".repeat(block.indent as usize)),
            AlignmentType::Left,
        ),
        BlockKind::Task => ("Body", "☐ ".into(), AlignmentType::Left),
        BlockKind::TaskDone => ("Body", "☑ ".into(), AlignmentType::Left),
        BlockKind::Poem => ("Poem", String::new(), AlignmentType::Left),
        BlockKind::SceneBreak => ("Body", String::new(), AlignmentType::Center),
        BlockKind::Rule => ("Body", String::new(), AlignmentType::Center),
        BlockKind::Table => ("Body", String::new(), AlignmentType::Left),
        BlockKind::Diagram => ("Body", String::new(), AlignmentType::Center),
        BlockKind::Paragraph => ("Body", String::new(), AlignmentType::Both),
        BlockKind::Character | BlockKind::Parenthetical => {
            ("Body", String::new(), AlignmentType::Center)
        }
        BlockKind::Transition => ("Body", String::new(), AlignmentType::Right),
        BlockKind::SceneHeading | BlockKind::Shot | BlockKind::Action | BlockKind::Dialogue => {
            ("Body", String::new(), AlignmentType::Left)
        }
    };
    let mut p = Paragraph::new().style(style).align(align);
    if block.kind == BlockKind::SceneBreak {
        return p.add_run(Run::new().add_text("⁂"));
    }
    if block.kind == BlockKind::Rule {
        return p.add_run(Run::new().add_text("———"));
    }
    if block.kind == BlockKind::Diagram {
        return p.add_run(Run::new().add_text(format!(
            "[diagram: {}]",
            block.image.as_deref().unwrap_or("")
        )));
    }
    if !prefix.is_empty() {
        p = p.add_run(Run::new().add_text(prefix));
    }
    for span in &block.spans {
        let text = &block.text[span.range.clone()];
        let mut run = Run::new();
        for (ix, piece) in text.split(LINE_BREAK).enumerate() {
            if ix > 0 {
                run = run.add_break(BreakType::TextWrapping);
            }
            if !piece.is_empty() {
                run = run.add_text(piece);
            }
        }
        let m = &span.marks;
        if m.bold {
            run = run.bold();
        }
        if m.italic {
            run = run.italic();
        }
        if m.underline || m.link.is_some() {
            run = run.underline("single");
        }
        if m.strike {
            run = run.strike();
        }
        if m.code {
            run = run.fonts(RunFonts::new().ascii("Menlo").hi_ansi("Menlo"));
        }
        p = p.add_run(run);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::Section;
    use nugget_doc::convert::from_markdown;

    #[test]
    fn builds_a_docx() {
        let doc = from_markdown("# Heading\n\nSome **bold** text.\n").unwrap();
        let m = Manuscript {
            title: "Test".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Chapter,
                title: "One".into(),
                blocks: doc.blocks(),
            }],
            ..Default::default()
        };
        let bytes = to_docx(&m).unwrap();
        assert_eq!(&bytes[..2], b"PK");
    }
}
