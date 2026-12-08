use nugget_doc::convert::blocks_to_markdown;

use crate::manuscript::{Manuscript, SectionKind};

/// The whole book as one Markdown file.
pub fn to_markdown(m: &Manuscript) -> String {
    let mut out = format!("# {}\n\n", m.title);
    if !m.subtitle.is_empty() {
        out.push_str(&format!("*{}*\n\n", m.subtitle));
    }
    if !m.author.is_empty() {
        out.push_str(&format!("{}\n\n", m.author));
    }
    for section in &m.sections {
        let heading = match section.kind {
            SectionKind::Divider => "#",
            SectionKind::Front | SectionKind::Back | SectionKind::Chapter => "##",
            SectionKind::Subsection => "###",
        };
        if !section.title.is_empty() {
            out.push_str(&format!("{heading} {}\n\n", section.title));
        } else if section.kind == SectionKind::Subsection {
            out.push_str("* * *\n\n");
        }
        if !section.blocks.is_empty() {
            out.push_str(&blocks_to_markdown(&section.blocks));
            out.push('\n');
        }
    }
    out
}
