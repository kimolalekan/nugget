//! PDF export: the manuscript becomes Typst source, which is typeset by the
//! Typst compiler embedded as a library. Fonts come from Typst's bundled set
//! plus the fonts installed on the system.

use std::path::{Component, PathBuf};
use std::sync::OnceLock;

use nugget_core::{BookTypography, ExportDefaults, role_family};
use nugget_doc::{Block, BlockKind, LINE_BREAK, Marks};
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Label};
use typst::introspection::Introspector;
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
use typst::utils::{LazyHash, PicoStr};
use typst::{Library, LibraryExt, World};
use typst_kit::fonts::FontStore;
use typst_layout::PagedDocument;

use crate::error::ExportError;
use crate::manuscript::{Manuscript, SectionKind};

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOptions {
    /// Trim size in inches.
    pub trim: (f32, f32),
    /// Body font families, in order of preference.
    pub fonts: Vec<String>,
    pub font_size_pt: f32,
    pub include_toc: bool,
    /// "classic", "modern" or "minimal".
    pub chapter_opening: String,
    pub one_section_per_page: bool,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            trim: (6.0, 9.0),
            fonts: vec![
                "Source Serif 4".into(),
                "Georgia".into(),
                "Libertinus Serif".into(),
            ],
            font_size_pt: 11.0,
            include_toc: true,
            chapter_opening: "classic".into(),
            one_section_per_page: false,
        }
    }
}

impl PdfOptions {
    pub fn from_template(export: &ExportDefaults) -> Self {
        Self {
            trim: export.trim_inches(),
            chapter_opening: export.chapter_opening.clone(),
            one_section_per_page: export.one_poem_per_page,
            ..Self::default()
        }
    }
}

/// Typesets the manuscript and returns PDF bytes.
pub fn to_pdf(m: &Manuscript, options: &PdfOptions) -> Result<Vec<u8>, ExportError> {
    let world = BookWorld::new(source_for(m, options), m.root.clone(), &m.fonts);
    let document: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))?;
    typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))
}

/// Typesets the manuscript and returns the number of printed pages.
pub fn manuscript_page_count(m: &Manuscript, options: &PdfOptions) -> Result<usize, ExportError> {
    let world = BookWorld::new(source_for(m, options), m.root.clone(), &m.fonts);
    let document: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))?;
    Ok(document.pages().len())
}

/// The Typst source for a book or a screenplay.
pub fn source_for(m: &Manuscript, options: &PdfOptions) -> String {
    if m.screenplay.is_some() {
        to_screenplay_typst(m)
    } else {
        to_typst_source(m, options)
    }
}

/// One section's printed page range, 1-based and inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionPages {
    pub start: usize,
    pub end: usize,
}

/// Page ranges for every section from one typesetting pass, plus the average
/// printed words per page used for estimates while a new count is running.
#[derive(Debug, Clone, PartialEq)]
pub struct ManuscriptPagination {
    pub total: usize,
    /// Indexed like [`Manuscript::sections`].
    pub sections: Vec<SectionPages>,
    /// The printed page where each paragraph starts, indexed like
    /// [`Manuscript::sections`]. Blocks that have no marker (empty paragraphs
    /// are dropped when building a manuscript) are absent from the list.
    pub paragraph_pages: Vec<Vec<usize>>,
    pub words_per_page: f32,
}

/// Typesets the manuscript once and reads each section's page range from
/// labels placed at the start of every section.
pub fn manuscript_pagination(
    m: &Manuscript,
    options: &PdfOptions,
) -> Result<ManuscriptPagination, ExportError> {
    let world = BookWorld::new(source_for(m, options), m.root.clone(), &m.fonts);
    let document: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))?;
    let total = document.pages().len();
    let introspector = document.introspector();

    let mut starts = Vec::with_capacity(m.sections.len());
    for index in 0..m.sections.len() {
        let label = Label::new(PicoStr::intern(&format!("ng-sec-{index}")));
        let page = label.and_then(|label| {
            introspector
                .query_label(label)
                .ok()
                .and_then(|content| content.location())
                .and_then(|location| introspector.page(location))
                .map(|page| page.get())
        });
        starts.push(page.unwrap_or_else(|| starts.last().copied().unwrap_or(1)));
    }

    let mut sections = Vec::with_capacity(m.sections.len());
    for (index, section) in m.sections.iter().enumerate() {
        let start = starts[index].clamp(1, total.max(1));
        let end = if is_top_level(section.kind) {
            (index + 1..m.sections.len())
                .find(|&next| is_top_level(m.sections[next].kind))
                .and_then(|next| starts.get(next).copied())
                .map(|next| next.saturating_sub(1))
                .unwrap_or(total)
        } else {
            starts
                .get(index + 1)
                .copied()
                .map(|next| next.saturating_sub(1))
                .unwrap_or(total)
        };
        sections.push(SectionPages {
            start,
            end: end.clamp(start, total.max(start)),
        });
    }

    // Every manuscript block starts with an invisible label, so the editor can
    // place a page indicator beside the paragraph at the top of its viewport.
    let mut paragraph_pages = Vec::with_capacity(m.sections.len());
    for (section_index, section) in m.sections.iter().enumerate() {
        let mut pages = Vec::with_capacity(section.blocks.len());
        let mut last = starts[section_index];
        for block_index in 0..section.blocks.len() {
            let label = Label::new(PicoStr::intern(&format!(
                "ng-p-{section_index}-{block_index}"
            )));
            let page = label
                .and_then(|label| {
                    introspector
                        .query_label(label)
                        .ok()
                        .and_then(|content| content.location())
                        .and_then(|location| introspector.page(location))
                        .map(|page| page.get())
                })
                .unwrap_or(last)
                .clamp(1, total.max(1));
            last = page;
            pages.push(page);
        }
        paragraph_pages.push(pages);
    }

    let words: usize = m
        .sections
        .iter()
        .flat_map(|section| section.blocks.iter())
        .map(|block| block.text.split_whitespace().count())
        .sum();
    let words_per_page = if total > 0 {
        (words as f32 / total as f32).max(1.0)
    } else {
        300.0
    };

    Ok(ManuscriptPagination {
        total,
        sections,
        paragraph_pages,
        words_per_page,
    })
}

fn is_top_level(kind: SectionKind) -> bool {
    matches!(
        kind,
        SectionKind::Front | SectionKind::Divider | SectionKind::Chapter | SectionKind::Back
    )
}

fn join_errors(errs: &[typst::diag::SourceDiagnostic]) -> String {
    errs.iter()
        .map(|e| e.message.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

/// The Typst source for the whole book. Useful for debugging layouts.
pub fn to_typst_source(m: &Manuscript, o: &PdfOptions) -> String {
    let (w, h) = o.trim;
    let mut families: Vec<String> = Vec::new();
    if let Some(typography) = m.typography.as_ref() {
        families.push(role_family(&typography.body).to_string());
    }
    for family in &o.fonts {
        if !families.iter().any(|existing| existing == family) {
            families.push(family.clone());
        }
    }
    let fonts = families
        .iter()
        .map(|f| typst_str(f))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = String::new();
    out.push_str(&format!(
        "#set document(title: {title}, author: {author})\n\
         #set page(width: {w}in, height: {h}in, margin: (inside: 0.85in, outside: 0.65in, top: 0.8in, bottom: 0.9in), binding: left)\n\
         #set text(font: ({fonts},), size: {size}pt, lang: {lang}, hyphenate: true)\n\
         #set par(justify: true, leading: 0.7em, spacing: 0.7em, first-line-indent: 1.2em)\n\
         #set heading(numbering: none)\n",
        title = typst_str(&m.title),
        author = typst_str(&m.author),
        size = o.font_size_pt,
        lang = typst_str(if m.language.is_empty() { "en" } else { &m.language }),
    ));
    let (gap, size) = match o.chapter_opening.as_str() {
        "minimal" => ("0.4in", "14pt"),
        "modern" => ("1.2in", "22pt"),
        _ => ("1.8in", "18pt"),
    };
    let (title_font, subtitle_font) = heading_fonts(m.typography.as_ref());
    out.push_str(&format!(
        "#show heading.where(level: 1): it => {{ pagebreak(weak: true); v({gap}); align(center, text(size: {size}, weight: \"regular\", {title_font}it.body)); v(0.5in) }}\n\
         #show heading.where(level: 2): it => {{ v(0.8em); align(center, text(size: 12pt, style: \"italic\", {subtitle_font}it.body)); v(0.4em) }}\n\
         #show heading.where(level: 3): it => {{ v(0.6em); text(weight: \"bold\", it.body); v(0.2em) }}\n"
    ));

    // Generated front pages: half title, title page, copyright, contents.
    if m.half_title {
        out.push_str(&format!(
            "#page(numbering: none)[#v(2.2in) #align(center, text(size: 16pt, {}))]\n",
            typst_str(&m.title)
        ));
    }
    if m.title_page {
        out.push_str("#page(numbering: none)[#align(center + horizon)[\n");
        out.push_str(&format!(
            "  #text(size: 26pt, weight: \"bold\", {})\n",
            typst_str(&m.title)
        ));
        if !m.subtitle.is_empty() {
            out.push_str(&format!(
                "  #v(0.6em) #text(size: 13pt, {})\n",
                typst_str(&m.subtitle)
            ));
        }
        if !m.author.is_empty() {
            out.push_str(&format!(
                "  #v(2in) #text(size: 12pt, tracking: 0.15em, upper({}))\n",
                typst_str(&m.author)
            ));
        }
        out.push_str("]]\n");
    }
    if !m.copyright.is_empty() {
        out.push_str("#page(numbering: none)[#set par(justify: false, first-line-indent: 0pt)\n#set text(size: 9pt)\n#align(bottom)[\n");
        for line in &m.copyright {
            if line.is_empty() {
                out.push_str("#v(0.8em)\n");
            } else {
                out.push_str(&format!("#{} \\\n", typst_str(line)));
            }
        }
        out.push_str("]]\n");
    }
    let has_front = m
        .sections
        .first()
        .is_some_and(|s| s.kind == SectionKind::Front);
    if m.contents && m.chapter_count() > 1 {
        out.push_str("#page(numbering: none)[#outline(title: [Contents], depth: 1)]\n");
    }
    if has_front {
        // Front matter is numbered i, ii, iii; the main text starts again at 1.
        out.push_str("#set page(numbering: \"i\")\n#counter(page).update(1)\n\n");
    } else {
        out.push_str("#set page(numbering: \"1\")\n#counter(page).update(1)\n\n");
    }

    let mut in_front = has_front;
    let mut first_in_chapter = true;
    for (index, section) in m.sections.iter().enumerate() {
        if in_front && section.kind != SectionKind::Front {
            in_front = false;
            out.push_str("#set page(numbering: \"1\")\n#counter(page).update(1)\n\n");
        }
        if section.is_untitled_matter() {
            // Dedication and epigraph: their own page, set high and centred,
            // no heading and not in the contents.
            out.push_str(&format!(
                "#pagebreak(weak: true)\n#metadata(none) <ng-sec-{index}>\n#v(1.6in)\n#align(center)[#set par(justify: false, first-line-indent: 0pt)\n#emph[\n"
            ));
            out.push_str(&blocks_to_typst(&section.blocks, index));
            out.push_str("]]\n#pagebreak()\n");
            first_in_chapter = true;
            continue;
        }
        match section.kind {
            SectionKind::Divider => {
                out.push_str("#pagebreak(weak: true)\n#v(2.5in)\n");
                out.push_str(&format!(
                    "#align(center, text(size: 20pt, {})) <ng-sec-{index}>\n#pagebreak()\n",
                    typst_str(&section.title)
                ));
                // Dividers often hold an epigraph or introduction.
                if !section.blocks.is_empty() {
                    out.push_str(&blocks_to_typst(&section.blocks, index));
                }
                first_in_chapter = true;
                continue;
            }
            SectionKind::Front | SectionKind::Back | SectionKind::Chapter => {
                if o.one_section_per_page {
                    out.push_str("#pagebreak(weak: true)\n");
                }
                out.push_str(&format!(
                    "#heading(level: 1, {}) <ng-sec-{index}>\n\n",
                    typst_str(&section.title)
                ));
                first_in_chapter = true;
            }
            SectionKind::Subsection => {
                if section.title.is_empty() {
                    out.push_str(&format!("#metadata(none) <ng-sec-{index}>\n"));
                    if !first_in_chapter {
                        out.push_str("#align(center)[⁂]\n\n");
                    }
                } else {
                    out.push_str(&format!(
                        "#heading(level: 2, outlined: false, {}) <ng-sec-{index}>\n\n",
                        typst_str(&section.title)
                    ));
                }
            }
        }
        if !section.blocks.is_empty() {
            out.push_str(&blocks_to_typst(&section.blocks, index));
            first_in_chapter = false;
        }
    }
    if m.first_lines_index {
        out.push_str(&first_lines_index(m));
    }
    out
}

/// "Index of first lines": every poem's first line, alphabetically, with the
/// page it starts on.
fn first_lines_index(m: &Manuscript) -> String {
    let mut entries: Vec<(String, usize)> = m
        .sections
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SectionKind::Chapter)
        .filter_map(|(index, s)| {
            s.blocks
                .iter()
                .find(|b| b.kind == BlockKind::Poem && !b.text.trim().is_empty())
                .map(|b| {
                    let line = b
                        .text
                        .split(LINE_BREAK)
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    (line, index)
                })
        })
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    entries.sort_by_key(|(line, _)| line.to_lowercase());
    let mut out = String::from(
        "#pagebreak(weak: true)\n#heading(level: 1, \"Index of first lines\")\n#set par(justify: false, first-line-indent: 0pt)\n",
    );
    for (line, index) in entries {
        out.push_str(&format!(
            "#{} #box(width: 1fr, repeat[.]) #context counter(page).at(<ng-sec-{index}>).first() \\\n",
            typst_str(&line)
        ));
    }
    out
}

/// A screenplay: US Letter, Courier 12 pt, standard margins and indents.
pub fn to_screenplay_typst(m: &Manuscript) -> String {
    let meta = m.screenplay.clone().unwrap_or_default();
    let mut out = String::new();
    out.push_str(&format!(
        "#set document(title: {title}, author: {author})\n\
         #set page(width: 8.5in, height: 11in, margin: (left: 1.5in, right: 1in, top: 1in, bottom: 1in), \
           header: context {{ let n = counter(page).get().first(); if n > 1 {{ align(right, str(n) + \".\") }} }}, numbering: none)\n\
         #set text(font: (\"Courier Prime\", \"Courier New\", \"Courier\"), size: 12pt, hyphenate: false)\n\
         #set par(justify: false, first-line-indent: 0pt, leading: 0.65em, spacing: 0pt)\n",
        title = typst_str(&m.title),
        author = typst_str(&m.author),
    ));
    // Title page.
    out.push_str("#page(header: none)[\n#v(3in)\n#align(center)[\n");
    out.push_str(&format!("#upper({})\n", typst_str(&m.title)));
    out.push_str("#v(2em)\nWritten by\n#v(1em)\n");
    out.push_str(&format!("#{}\n", typst_str(&m.author)));
    if !meta.based_on.is_empty() {
        out.push_str(&format!("#v(2em)\n#{}\n", typst_str(&meta.based_on)));
    }
    out.push_str("]\n#place(bottom + left)[");
    for line in meta.contact.lines() {
        out.push_str(&format!("#{} \\\n", typst_str(line)));
    }
    out.push_str("]\n#place(bottom + right)[");
    if !meta.draft.is_empty() {
        out.push_str(&format!("#{} \\\n", typst_str(&meta.draft)));
    }
    if !meta.registration.is_empty() {
        out.push_str(&format!("#{} \\\n", typst_str(&meta.registration)));
    }
    out.push_str("]\n]\n#counter(page).update(1)\n\n");

    let acts = meta.prints_acts();
    let mut open_act: Option<String> = None;
    for (index, section) in m.sections.iter().enumerate() {
        out.push_str(&format!("#metadata(none) <ng-sec-{index}>\n"));
        if section.kind == SectionKind::Divider {
            if acts {
                if let Some(act) = open_act.take() {
                    out.push_str(&format!(
                        "#v(1em)\n#align(center)[#underline[END OF #{}]]\n#pagebreak()\n",
                        typst_upper_str(&act)
                    ));
                }
                out.push_str(&format!(
                    "#align(center)[#underline[#{}]]\n#v(1em)\n",
                    typst_upper_str(&section.title)
                ));
                open_act = Some(section.title.clone());
            }
            continue;
        }
        for (block_index, block) in section.blocks.iter().enumerate() {
            out.push_str(&format!("#metadata(none) <ng-p-{index}-{block_index}>"));
            out.push_str(&screenplay_block_typst(block));
        }
    }
    if acts && let Some(act) = open_act {
        out.push_str(&format!(
            "#v(1em)\n#align(center)[#underline[END OF #{}]]\n",
            typst_upper_str(&act)
        ));
    }
    out
}

fn typst_upper_str(text: &str) -> String {
    typst_str(&text.to_uppercase())
}

/// One screenplay element. A blank line in a script is one line of 12 pt
/// Courier, so spacing is in `1em` steps.
fn screenplay_block_typst(block: &Block) -> String {
    let inline = inline_typst(block);
    let upper = |s: &str| format!("#upper[{s}]");
    match block.kind {
        BlockKind::SceneHeading => format!(
            "#block(above: 2em, below: 1em, sticky: true)[{}]\n",
            upper(&inline)
        ),
        BlockKind::Shot => format!(
            "#block(above: 1em, below: 1em, sticky: true)[{}]\n",
            upper(&inline)
        ),
        BlockKind::Character => format!(
            "#block(above: 1em, below: 0pt, sticky: true, inset: (left: 2.2in))[{}]\n",
            upper(&inline)
        ),
        BlockKind::Parenthetical => {
            let text = block.text.trim();
            let wrapped = if text.starts_with('(') {
                inline
            } else {
                format!("({inline})")
            };
            format!(
                "#block(above: 0pt, below: 0pt, sticky: true, inset: (left: 1.6in, right: 2.4in))[{wrapped}]\n"
            )
        }
        BlockKind::Dialogue => {
            format!("#block(above: 0pt, below: 1em, inset: (left: 1in, right: 1.5in))[{inline}]\n")
        }
        BlockKind::Transition => format!(
            "#block(above: 1em, below: 1em)[#align(right)[{}]]\n",
            upper(&inline)
        ),
        BlockKind::Action | BlockKind::Paragraph => {
            format!("#block(above: 0pt, below: 1em)[{inline}]\n")
        }
        BlockKind::SceneBreak | BlockKind::Rule | BlockKind::Diagram => String::new(),
        _ => format!("#block(above: 0pt, below: 1em)[{inline}]\n"),
    }
}

fn blocks_to_typst(blocks: &[Block], section: usize) -> String {
    let mut out = String::new();
    let mut in_poem = false;
    for (block_index, block) in blocks.iter().enumerate() {
        if in_poem && block.kind != BlockKind::Poem {
            out.push_str("]\n\n");
            in_poem = false;
        }
        let inline = inline_typst(block);
        let indent = "  ".repeat(block.indent as usize);
        // An invisible marker at the start of every block, read back by the
        // pagination pass to learn which printed page each paragraph begins on.
        let label = format!("<ng-p-{section}-{block_index}>");
        let marker = format!("#metadata(none) {label}");
        match block.kind {
            BlockKind::Paragraph => out.push_str(&format!("{marker}{inline}\n\n")),
            BlockKind::Heading1 => out.push_str(&format!(
                "#heading(level: 2, outlined: false)[{inline}] {label}\n\n"
            )),
            BlockKind::Heading2 | BlockKind::Heading3 => out.push_str(&format!(
                "#heading(level: 3, outlined: false)[{inline}] {label}\n\n"
            )),
            BlockKind::Quote => {
                out.push_str(&format!("#quote(block: true)[{inline}] {label}\n\n"))
            }
            BlockKind::Epigraph => out.push_str(&format!(
                "{marker}\n#align(right, block(width: 70%, align(left, emph[{inline}])))\n#v(1em)\n\n"
            )),
            BlockKind::Bullet => out.push_str(&format!("{indent}- {marker}{inline}\n")),
            BlockKind::Ordered => out.push_str(&format!("{indent}+ {marker}{inline}\n")),
            BlockKind::Task => out.push_str(&format!("{indent}- ☐ {marker}{inline}\n")),
            BlockKind::TaskDone => out.push_str(&format!("{indent}- ☑ {marker}{inline}\n")),
            BlockKind::SceneBreak => {
                out.push_str(&format!("{marker}\n#align(center)[⁂]\n\n"))
            }
            BlockKind::Rule => out.push_str(&format!("#line(length: 100%) {label}\n\n")),
            BlockKind::Table => out.push_str(&format!("{marker}{inline}\n\n")),
            BlockKind::Diagram => {
                let path = block.image.as_deref().unwrap_or("").replace('\\', "/");
                out.push_str(&format!(
                    "#image(\"{}\", width: 80%) {label}\n\n",
                    path
                ));
            }
            BlockKind::SceneHeading
            | BlockKind::Action
            | BlockKind::Character
            | BlockKind::Parenthetical
            | BlockKind::Dialogue
            | BlockKind::Transition
            | BlockKind::Shot => {
                out.push_str(&marker);
                out.push_str(&screenplay_block_typst(block));
            }
            BlockKind::Poem => {
                if !in_poem {
                    out.push_str("#block[#set par(justify: false, first-line-indent: 0pt)\n");
                    in_poem = true;
                }
                if block.text.trim().is_empty() {
                    out.push_str(&format!("{marker}#v(0.9em)\n"));
                } else {
                    let lead = block.text.len() - block.text.trim_start_matches(' ').len();
                    out.push_str(&marker);
                    if lead > 0 {
                        out.push_str(&format!("#h({}em)", lead as f32 * 0.5));
                    }
                    out.push_str(&format!("{inline} \\\n"));
                }
            }
        }
        if !block.kind.is_list() && !matches!(block.kind, BlockKind::Poem) {
            continue;
        }
    }
    if in_poem {
        out.push_str("]\n\n");
    }
    out.push('\n');
    out
}

fn inline_typst(block: &Block) -> String {
    let mut out = String::new();
    for span in &block.spans {
        let mut raw = &block.text[span.range.clone()];
        if block.kind == BlockKind::Poem && span.range.start == 0 {
            raw = raw.trim_start_matches(' ');
        }
        if raw.is_empty() {
            continue;
        }
        let mut first = true;
        for piece in raw.split(LINE_BREAK) {
            if !first {
                out.push_str("#linebreak()");
            }
            first = false;
            if piece.is_empty() {
                continue;
            }
            out.push('#');
            out.push_str(&wrap(typst_str(piece), &span.marks));
        }
    }
    out
}

fn wrap(mut expr: String, m: &Marks) -> String {
    if m.code {
        expr = format!("raw({expr})");
    }
    if m.strike {
        expr = format!("strike({expr})");
    }
    if m.underline {
        expr = format!("underline({expr})");
    }
    if m.italic {
        expr = format!("emph({expr})");
    }
    if m.bold {
        expr = format!("strong({expr})");
    }
    if m.small_caps {
        expr = format!("smallcaps({expr})");
    }
    if m.superscript {
        expr = format!("super({expr})");
    }
    if m.subscript {
        expr = format!("sub({expr})");
    }
    if let Some(url) = &m.link {
        expr = format!("link({}, {expr})", typst_str(url));
    }
    expr
}

/// A Typst string literal.
pub(crate) fn typst_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

// --------------------------------------------------------------- the world

fn heading_fonts(typography: Option<&BookTypography>) -> (String, String) {
    let Some(typography) = typography else {
        return (String::new(), String::new());
    };
    let title = format!("font: {}, ", typst_str(role_family(&typography.title)));
    let subtitle = format!("font: {}, ", typst_str(role_family(&typography.subtitle)));
    (title, subtitle)
}

static EXTRA_FONTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

/// Registers font files (the app's bundled families) with the Typst world.
/// Call once at startup, before the first compile.
pub fn register_fonts(fonts: Vec<Vec<u8>>) {
    let _ = EXTRA_FONTS.set(fonts);
}

/// The font entries shared by every Typst compile: Typst's embedded fonts,
/// the app's bundled families and the system's fonts. Scanning system fonts
/// once keeps per-compile stores cheap.
enum BaseFont {
    Loaded(Font, typst::text::FontInfo),
    Path(PathBuf, u32, typst::text::FontInfo),
}

fn base_fonts() -> &'static [BaseFont] {
    static BASE: OnceLock<Vec<BaseFont>> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut entries = Vec::new();
        for (font, info) in typst_kit::fonts::embedded() {
            entries.push(BaseFont::Loaded(font, info));
        }
        if let Some(extra) = EXTRA_FONTS.get() {
            for bytes in extra {
                for font in Font::iter(Bytes::new(bytes.clone())) {
                    let info = font.info().clone();
                    entries.push(BaseFont::Loaded(font, info));
                }
            }
        }
        for (path, info) in typst_kit::fonts::system() {
            entries.push(BaseFont::Path(path.path, path.index, info));
        }
        entries
    })
}

fn push_font_bytes(store: &mut FontStore, bytes: &[u8]) {
    for font in Font::iter(Bytes::new(bytes.to_vec())) {
        let info = font.info().clone();
        store.push((font, info));
    }
}

fn base_store() -> FontStore {
    let mut store = FontStore::new();
    for entry in base_fonts() {
        match entry {
            BaseFont::Loaded(font, info) => store.push((font.clone(), info.clone())),
            BaseFont::Path(path, index, info) => store.push((
                typst_kit::fonts::FontPath {
                    path: path.clone(),
                    index: *index,
                },
                info.clone(),
            )),
        }
    }
    store
}

pub(crate) fn fonts() -> &'static FontStore {
    static FONTS: OnceLock<FontStore> = OnceLock::new();
    FONTS.get_or_init(base_store)
}

struct BookWorld {
    library: LazyHash<Library>,
    source: Source,
    root: Option<PathBuf>,
    fonts: Option<FontStore>,
}

impl BookWorld {
    fn new(text: String, root: Option<PathBuf>, extra: &[crate::fonts::FontAsset]) -> Self {
        let fonts = if extra.is_empty() {
            None
        } else {
            let mut store = base_store();
            for asset in extra {
                push_font_bytes(&mut store, &asset.bytes);
            }
            Some(store)
        };
        Self {
            library: LazyHash::new(Library::default()),
            source: Source::detached(text),
            root,
            fonts,
        }
    }

    fn store(&self) -> &FontStore {
        self.fonts.as_ref().unwrap_or_else(|| fonts())
    }
}

impl World for BookWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.store().book()
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() {
            Ok(self.source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let Some(root) = self.root.as_ref() else {
            return Err(FileError::AccessDenied);
        };
        let relative = id.vpath().get_without_slash();
        if relative.is_empty() {
            return Err(FileError::NotFound(root.clone()));
        }
        let path = PathBuf::from(relative);
        // Only project-relative files may be read; never escape the root.
        if path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir | Component::RootDir))
        {
            return Err(FileError::AccessDenied);
        }
        let full = root.join(path);
        std::fs::read(&full)
            .map(Bytes::new)
            .map_err(|err| FileError::from_io(err, &full))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.store().font(index)
    }

    fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::Section;
    use nugget_doc::convert::from_markdown;

    fn sample() -> Manuscript {
        let ch = from_markdown("Curiosity rarely begins with *ignorance*. It begins with **a little** knowledge \"quoted\" and #hash.\n\n- one\n- two\n\n> A quote\n").unwrap();
        let poem = from_markdown("I held a question like a stone\\\n\u{00A0}\u{00A0}\u{00A0}\u{00A0}in the hour before sleep.\n").unwrap();
        Manuscript {
            title: "Why We Wonder".into(),
            subtitle: "The Science, Practice and Meaning of Curiosity".into(),
            author: "A. Writer".into(),
            language: "en".into(),
            sections: vec![
                Section {
                    matter: None,
                    kind: SectionKind::Divider,
                    title: "Part One".into(),
                    blocks: vec![],
                },
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "The Itch of Not Knowing".into(),
                    blocks: ch.blocks(),
                },
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "Before the Answer".into(),
                    blocks: poem.blocks(),
                },
            ],
            root: None,
            ..Default::default()
        }
    }

    #[test]
    fn source_escapes_text() {
        let src = to_typst_source(&sample(), &PdfOptions::default());
        assert!(src.contains("#emph(\"ignorance\")"));
        assert!(src.contains("\\\"quoted\\\""));
        assert!(src.contains("#h(2em)"));
    }

    #[test]
    fn typesets_front_matter_copyright_and_first_lines() {
        let dedication = from_markdown("For Ada, who asked why.\n").unwrap();
        let poem = from_markdown("I keep a jar\\\nof questions.\n").unwrap();
        let mut poem_blocks = poem.blocks();
        for block in &mut poem_blocks {
            block.kind = BlockKind::Poem;
        }
        let m = Manuscript {
            title: "Question Jar".into(),
            author: "A. Writer".into(),
            title_page: true,
            half_title: true,
            contents: true,
            first_lines_index: true,
            copyright: vec![
                "Copyright © 2026 A. Writer".into(),
                "All rights reserved.".into(),
                String::new(),
                "ISBN 9780306406157 (paperback)".into(),
            ],
            sections: vec![
                Section {
                    matter: Some(nugget_core::MatterPage::Dedication),
                    kind: SectionKind::Front,
                    title: "Dedication".into(),
                    blocks: dedication.blocks(),
                },
                Section {
                    matter: Some(nugget_core::MatterPage::Preface),
                    kind: SectionKind::Front,
                    title: "Preface".into(),
                    blocks: dedication.blocks(),
                },
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "Jar".into(),
                    blocks: poem_blocks.clone(),
                },
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "Again".into(),
                    blocks: poem_blocks,
                },
            ],
            ..Default::default()
        };
        let src = to_typst_source(&m, &PdfOptions::default());
        assert!(src.contains("numbering: \"i\""));
        assert!(src.contains("Index of first lines"));
        let pdf = to_pdf(&m, &PdfOptions::default()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn typesets_a_screenplay() {
        let block = |kind: BlockKind, text: &str| Block {
            kind,
            indent: 0,
            text: text.into(),
            spans: vec![nugget_doc::Span {
                range: 0..text.len(),
                marks: Default::default(),
            }],
            range: 0..text.len(),
            image: None,
        };
        let m = Manuscript {
            title: "Number 12".into(),
            author: "A. Writer".into(),
            screenplay: Some(crate::manuscript::ScreenplayMeta {
                format: "tv_half".into(),
                draft: "First draft".into(),
                contact: "a@example.com".into(),
                ..Default::default()
            }),
            sections: vec![
                Section {
                    matter: None,
                    kind: SectionKind::Divider,
                    title: "Cold open".into(),
                    blocks: vec![],
                },
                Section {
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
                },
            ],
            ..Default::default()
        };
        let src = source_for(&m, &PdfOptions::default());
        assert!(src.contains("Courier Prime"));
        assert!(src.contains("END OF"));
        let pdf = to_pdf(&m, &PdfOptions::default()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn typesets_a_pdf() {
        let pdf = to_pdf(&sample(), &PdfOptions::default()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() > 1_000);
    }

    #[test]
    fn exports_a_diagram_image_from_the_project_root() {
        let root = std::env::temp_dir().join(format!(
            "nugget-pdf-image-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let figures = root.join("figures");
        std::fs::create_dir_all(&figures).unwrap();
        // A 1x1 transparent PNG.
        const PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(figures.join("tiny.png"), PNG).unwrap();
        let diagram = Block {
            kind: BlockKind::Diagram,
            indent: 0,
            text: String::new(),
            spans: Vec::new(),
            range: 0..0,
            image: Some("figures/tiny.png".into()),
        };
        let manuscript = Manuscript {
            title: "Image".into(),
            subtitle: String::new(),
            author: String::new(),
            language: "en".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Chapter,
                title: "One".into(),
                blocks: vec![diagram],
            }],
            root: Some(root.clone()),
            ..Default::default()
        };
        let pdf = to_pdf(&manuscript, &PdfOptions::default()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pagination_marks_every_section() {
        let pagination = manuscript_pagination(&sample(), &PdfOptions::default()).unwrap();
        assert!(pagination.total >= 2);
        assert_eq!(pagination.sections.len(), 3);
        for section in &pagination.sections {
            assert!(section.start >= 1);
            assert!(section.end >= section.start);
            assert!(section.end <= pagination.total);
        }
        // Top-level sections end where the next top-level section starts.
        assert!(pagination.sections[0].end < pagination.sections[1].start);
        assert_eq!(pagination.sections[2].end, pagination.total);
        assert!(pagination.words_per_page >= 1.0);
    }

    #[test]
    fn pagination_maps_every_paragraph_to_a_page() {
        let manuscript = sample();
        let pagination = manuscript_pagination(&manuscript, &PdfOptions::default()).unwrap();
        assert_eq!(pagination.paragraph_pages.len(), manuscript.sections.len());
        for (index, (section, pages)) in manuscript
            .sections
            .iter()
            .zip(&pagination.paragraph_pages)
            .enumerate()
        {
            assert_eq!(pages.len(), section.blocks.len());
            let range = pagination.sections[index];
            for pair in pages.windows(2) {
                assert!(pair[1] >= pair[0], "pages should not move backwards");
            }
            for page in pages {
                assert!(*page >= range.start);
                assert!(*page <= range.end);
            }
        }
    }

    #[test]
    fn paragraphs_in_a_mid_book_chapter_map_to_its_pages() {
        let mut text = String::new();
        for index in 0..90 {
            text.push_str(&format!("Paragraph {index} fills the page with prose.\n\n"));
        }
        let first = from_markdown(&text).unwrap();
        let second = from_markdown(&text).unwrap();
        let manuscript = Manuscript {
            title: "Long".into(),
            subtitle: String::new(),
            author: "A. Writer".into(),
            language: "en".into(),
            sections: vec![
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "One".into(),
                    blocks: first.blocks(),
                },
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "Two".into(),
                    blocks: second.blocks(),
                },
            ],
            root: None,
            ..Default::default()
        };
        let pagination = manuscript_pagination(&manuscript, &PdfOptions::default()).unwrap();
        let mid = &pagination.sections[1];
        assert!(mid.start > 1, "the second chapter starts mid-book");
        let pages = &pagination.paragraph_pages[1];
        assert_eq!(pages.len(), manuscript.sections[1].blocks.len());
        assert_eq!(
            pages[0], mid.start,
            "the chapter starts with its first paragraph"
        );
        assert!(pages.last().copied().unwrap() <= mid.end);
        assert!(
            pages.last().copied().unwrap() > pages[0],
            "a long chapter should span more than one page"
        );
    }

    #[test]
    fn a_paragraph_spanning_two_pages_reports_its_start_page() {
        let mut text = "word ".repeat(2_000);
        text.push_str("\n\nAfter the long paragraph.\n");
        let chapter = from_markdown(&text).unwrap();
        let manuscript = Manuscript {
            title: "Span".into(),
            subtitle: String::new(),
            author: "A. Writer".into(),
            language: "en".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Chapter,
                title: "One".into(),
                blocks: chapter.blocks(),
            }],
            root: None,
            ..Default::default()
        };
        let pagination = manuscript_pagination(&manuscript, &PdfOptions::default()).unwrap();
        let pages = &pagination.paragraph_pages[0];
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0], pagination.sections[0].start);
        assert!(
            pages[1] > pages[0],
            "the paragraph after the long one starts on a later page"
        );
        assert!(
            pages[0] < pagination.sections[0].end,
            "the long paragraph itself spans pages, but its marker stays at its start"
        );
    }

    #[test]
    fn pagination_handles_untitled_scenes() {
        let mut manuscript = sample();
        let scene = from_markdown("The night was quiet.\n\nIt stayed quiet.\n").unwrap();
        manuscript.sections.insert(
            2,
            Section {
                matter: None,
                kind: SectionKind::Subsection,
                title: String::new(),
                blocks: scene.blocks(),
            },
        );
        let pagination = manuscript_pagination(&manuscript, &PdfOptions::default()).unwrap();
        assert_eq!(pagination.sections.len(), 4);
        for section in &pagination.sections {
            assert!(section.start >= 1);
            assert!(section.end >= section.start);
            assert!(section.end <= pagination.total);
        }
    }

    #[test]
    fn an_untitled_scene_is_marked_where_it_bloats_to_a_new_page() {
        let mut text = String::new();
        for _ in 0..120 {
            text.push_str("A long paragraph that fills the page and keeps going.\n\n");
        }
        let chapter = from_markdown(&text).unwrap();
        let scene = from_markdown("A short scene after the long chapter.\n").unwrap();
        let manuscript = Manuscript {
            title: "Long".into(),
            subtitle: String::new(),
            author: "A. Writer".into(),
            language: "en".into(),
            sections: vec![
                Section {
                    matter: None,
                    kind: SectionKind::Chapter,
                    title: "Long chapter".into(),
                    blocks: chapter.blocks(),
                },
                Section {
                    matter: None,
                    kind: SectionKind::Subsection,
                    title: String::new(),
                    blocks: scene.blocks(),
                },
            ],
            root: None,
            ..Default::default()
        };
        let pagination = manuscript_pagination(&manuscript, &PdfOptions::default()).unwrap();
        assert_eq!(pagination.sections.len(), 2);
        assert!(
            pagination.sections[1].start > pagination.sections[0].start,
            "the scene marker should land on a later page"
        );
        assert_eq!(pagination.sections[1].end, pagination.total);
    }
}
