//! Screenplay interchange formats: Fountain (plain text) and Final Draft
//! (.fdx, XML).

use nugget_doc::convert::{escape_html, parenthesize};
use nugget_doc::{Block, BlockKind, LINE_BREAK};

use crate::manuscript::{Manuscript, SectionKind};

fn plain(block: &Block) -> String {
    block.text.replace(LINE_BREAK, "\n").replace('\u{FFFC}', "")
}

/// The script as Fountain (fountain.io).
pub fn to_fountain(m: &Manuscript) -> String {
    let meta = m.screenplay.clone().unwrap_or_default();
    let mut out = String::new();
    out.push_str(&format!("Title: {}\n", m.title));
    out.push_str("Credit: Written by\n");
    out.push_str(&format!("Author: {}\n", m.author));
    if !meta.based_on.is_empty() {
        out.push_str(&format!("Source: {}\n", meta.based_on));
    }
    if !meta.draft.is_empty() {
        out.push_str(&format!("Draft date: {}\n", meta.draft));
    }
    if !meta.contact.is_empty() {
        out.push_str("Contact:\n");
        for line in meta.contact.lines() {
            out.push_str(&format!("    {line}\n"));
        }
    }
    out.push('\n');

    for section in &m.sections {
        if section.kind == SectionKind::Divider {
            // Acts become Fountain sections (outline only, never printed).
            out.push_str(&format!("# {}\n\n", section.title));
            continue;
        }
        let blocks = &section.blocks;
        for (index, block) in blocks.iter().enumerate() {
            let text = plain(block);
            let next = blocks.get(index + 1).map(|b| b.kind);
            let tight_after = matches!(
                (block.kind, next),
                (
                    BlockKind::Character | BlockKind::Parenthetical,
                    Some(BlockKind::Parenthetical | BlockKind::Dialogue)
                ) | (BlockKind::Dialogue, Some(BlockKind::Parenthetical))
            );
            match block.kind {
                BlockKind::SceneHeading => {
                    let upper = text.to_uppercase();
                    // Force a heading that doesn't start with INT./EXT.
                    let known = ["INT", "EXT", "EST", "I/E"]
                        .iter()
                        .any(|prefix| upper.starts_with(prefix));
                    out.push_str(if known { "" } else { "." });
                    out.push_str(&upper);
                }
                BlockKind::Character => out.push_str(&format!("@{}", text.to_uppercase())),
                BlockKind::Parenthetical => out.push_str(&parenthesize(&text)),
                BlockKind::Dialogue => out.push_str(&text),
                BlockKind::Transition => out.push_str(&format!("> {}", text.to_uppercase())),
                // Shots and action are forced action so they never read as a
                // character name.
                BlockKind::Shot => out.push_str(&format!("!{}", text.to_uppercase())),
                BlockKind::SceneBreak | BlockKind::Rule | BlockKind::Diagram => continue,
                _ => out.push_str(&format!("!{text}")),
            }
            out.push_str(if tight_after { "\n" } else { "\n\n" });
        }
    }
    out
}

fn fdx_type(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::SceneHeading => "Scene Heading",
        BlockKind::Character => "Character",
        BlockKind::Parenthetical => "Parenthetical",
        BlockKind::Dialogue => "Dialogue",
        BlockKind::Transition => "Transition",
        BlockKind::Shot => "Shot",
        _ => "Action",
    }
}

/// The script as a Final Draft document.
pub fn to_fdx(m: &Manuscript) -> String {
    let meta = m.screenplay.clone().unwrap_or_default();
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\" ?>\n\
         <FinalDraft DocumentType=\"Script\" Template=\"No\" Version=\"5\">\n<Content>\n",
    );
    let acts = meta.prints_acts();
    for section in &m.sections {
        if section.kind == SectionKind::Divider {
            if acts {
                out.push_str(&format!(
                    "<Paragraph Type=\"New Act\"><Text>{}</Text></Paragraph>\n",
                    escape_html(&section.title.to_uppercase())
                ));
            }
            continue;
        }
        for block in &section.blocks {
            if matches!(
                block.kind,
                BlockKind::SceneBreak | BlockKind::Rule | BlockKind::Diagram
            ) {
                continue;
            }
            let mut text = plain(block);
            if block.kind == BlockKind::Parenthetical {
                text = parenthesize(&text);
            }
            out.push_str(&format!(
                "<Paragraph Type=\"{}\"><Text>{}</Text></Paragraph>\n",
                fdx_type(block.kind),
                escape_html(&text)
            ));
        }
    }
    out.push_str("</Content>\n<TitlePage>\n<Content>\n");
    let centred = |text: &str| {
        format!(
            "<Paragraph Alignment=\"Center\" Type=\"Text\"><Text>{}</Text></Paragraph>\n",
            escape_html(text)
        )
    };
    out.push_str(&centred(&m.title.to_uppercase()));
    out.push_str(&centred("Written by"));
    out.push_str(&centred(&m.author));
    if !meta.based_on.is_empty() {
        out.push_str(&centred(&meta.based_on));
    }
    for line in meta.contact.lines().chain(meta.draft.lines()) {
        out.push_str(&format!(
            "<Paragraph Alignment=\"Left\" Type=\"Text\"><Text>{}</Text></Paragraph>\n",
            escape_html(line)
        ));
    }
    out.push_str("</Content>\n</TitlePage>\n</FinalDraft>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::{ScreenplayMeta, Section};

    fn block(kind: BlockKind, text: &str) -> Block {
        Block {
            kind,
            indent: 0,
            text: text.into(),
            spans: vec![nugget_doc::Span {
                range: 0..text.len(),
                marks: Default::default(),
            }],
            range: 0..text.len(),
            image: None,
        }
    }

    fn script() -> Manuscript {
        Manuscript {
            title: "Number 12".into(),
            author: "A. Writer".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Subsection,
                title: String::new(),
                blocks: vec![
                    block(BlockKind::SceneHeading, "int. kitchen – night"),
                    block(BlockKind::Action, "Ada drops the cup."),
                    block(BlockKind::Character, "ada"),
                    block(BlockKind::Parenthetical, "whispering"),
                    block(BlockKind::Dialogue, "I didn't break it."),
                    block(BlockKind::Transition, "cut to:"),
                ],
            }],
            screenplay: Some(ScreenplayMeta {
                format: "feature".into(),
                draft: "First draft".into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn fountain_marks_each_element() {
        let text = to_fountain(&script());
        assert!(text.contains("Title: Number 12"));
        assert!(text.contains("INT. KITCHEN – NIGHT\n\n"));
        assert!(text.contains("!Ada drops the cup."));
        assert!(text.contains("@ADA\n(whispering)\nI didn't break it.\n\n"));
        assert!(text.contains("> CUT TO:"));
    }

    #[test]
    fn fdx_uses_final_draft_paragraph_types() {
        let xml = to_fdx(&script());
        assert!(
            xml.contains("<Paragraph Type=\"Scene Heading\"><Text>int. kitchen – night</Text>")
        );
        assert!(xml.contains("<Paragraph Type=\"Parenthetical\"><Text>(whispering)</Text>"));
        assert!(xml.contains("<TitlePage>"));
    }
}
