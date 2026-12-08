//! Conversions between chapters and Markdown / HTML / plain text.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::document::{BlockSpec, ChapterDoc, DocError};
use crate::schema::{Block, BlockKind, LINE_BREAK, Marks, table_cell_ranges};

// ------------------------------------------------------------------ Markdown

/// Renders a chapter as CommonMark (with strikethrough and task lists).
pub fn to_markdown(doc: &ChapterDoc) -> String {
    blocks_to_markdown(&doc.blocks())
}

/// Character, parenthetical and dialogue lines sit together with no gap.
fn dialogue_follows(prev: BlockKind, next: BlockKind) -> bool {
    matches!(
        (prev, next),
        (
            BlockKind::Character,
            BlockKind::Parenthetical | BlockKind::Dialogue
        ) | (BlockKind::Parenthetical, BlockKind::Dialogue)
            | (BlockKind::Dialogue, BlockKind::Parenthetical)
    )
}

/// `whispering` → `(whispering)`; already wrapped text is left alone.
pub fn parenthesize(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.starts_with('(') && trimmed.ends_with(')') {
        trimmed.to_string()
    } else {
        format!("({trimmed})")
    }
}

pub fn blocks_to_markdown(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut ordered_counter: Vec<u32> = Vec::new();
    for (ix, block) in blocks.iter().enumerate() {
        let prev = ix.checked_sub(1).map(|p| blocks[p].kind);
        let tight = matches!(prev, Some(p) if (p.is_list() && block.kind.is_list()) || (p == BlockKind::Poem && block.kind == BlockKind::Poem) || (p == BlockKind::Table && block.kind == BlockKind::Table) || dialogue_follows(p, block.kind));
        if ix > 0 {
            out.push_str(if tight { "\n" } else { "\n\n" });
        }
        let indent = "  ".repeat(block.indent as usize);
        if block.kind != BlockKind::Ordered {
            ordered_counter.clear();
        }
        let inline = inline_markdown(block);
        match block.kind {
            BlockKind::Paragraph => out.push_str(&inline),
            BlockKind::Heading1 => out.push_str(&format!("# {inline}")),
            BlockKind::Heading2 => out.push_str(&format!("## {inline}")),
            BlockKind::Heading3 => out.push_str(&format!("### {inline}")),
            BlockKind::Quote => out.push_str(&format!("> {inline}")),
            BlockKind::Epigraph => out.push_str(&format!("> *{inline}*")),
            BlockKind::Bullet => out.push_str(&format!("{indent}- {inline}")),
            BlockKind::Task => out.push_str(&format!("{indent}- [ ] {inline}")),
            BlockKind::TaskDone => out.push_str(&format!("{indent}- [x] {inline}")),
            BlockKind::Ordered => {
                let level = block.indent as usize;
                ordered_counter.resize(level + 1, 0);
                ordered_counter[level] += 1;
                out.push_str(&format!("{indent}{}. {inline}", ordered_counter[level]));
            }
            BlockKind::Poem => {
                // Preserve leading spaces with non-breaking spaces, and keep the
                // line break to the next poem line with a trailing backslash.
                let lead = block.text.len() - block.text.trim_start_matches(' ').len();
                let body = &inline[lead.min(inline.len())..];
                out.push_str(&"\u{00A0}".repeat(lead));
                out.push_str(body);
                if blocks
                    .get(ix + 1)
                    .is_some_and(|b| b.kind == BlockKind::Poem)
                {
                    out.push('\\');
                }
            }
            BlockKind::SceneBreak => out.push_str("* * *"),
            BlockKind::Rule => out.push_str("---"),
            BlockKind::Table => {
                let cells = table_cell_ranges(&block.text);
                let rendered: Vec<String> = cells
                    .iter()
                    .map(|range| cell_markdown(block, range))
                    .collect();
                out.push_str("| ");
                out.push_str(&rendered.join(" | "));
                out.push_str(" |");
                if prev != Some(BlockKind::Table) {
                    // The first row is the header; a table needs a delimiter row.
                    let rule = vec!["---"; rendered.len()].join(" | ");
                    out.push('\n');
                    out.push_str(&format!("| {rule} |"));
                }
            }
            BlockKind::Diagram => {
                let path = block.image.as_deref().unwrap_or("");
                let alt = if block.text.trim().is_empty() {
                    "diagram"
                } else {
                    inline.as_str()
                };
                out.push_str(&format!("![{alt}]({path})"));
            }
            // Screenplay elements in Fountain style, so the Markdown export
            // stays readable and re-importable.
            BlockKind::SceneHeading | BlockKind::Character | BlockKind::Shot => {
                out.push_str(&inline.to_uppercase())
            }
            BlockKind::Transition => out.push_str(&format!("> {}", inline.to_uppercase())),
            BlockKind::Parenthetical => out.push_str(&parenthesize(&inline)),
            BlockKind::Action | BlockKind::Dialogue => out.push_str(&inline),
        }
    }
    out.push('\n');
    out
}

fn inline_markdown(block: &Block) -> String {
    let mut out = String::new();
    for span in &block.spans {
        out.push_str(&span_markdown(&block.text[span.range.clone()], &span.marks));
    }
    out
}

fn cell_markdown(block: &Block, range: &std::ops::Range<usize>) -> String {
    let mut out = String::new();
    for span in &block.spans {
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        if start < end {
            out.push_str(&span_markdown(&block.text[start..end], &span.marks));
        }
    }
    out
}

fn span_markdown(raw: &str, m: &Marks) -> String {
    if m.code {
        return format!("`{raw}`");
    }
    let mut text = escape_markdown(raw).replace(LINE_BREAK, "  \n");
    if m.strike {
        text = format!("~~{text}~~");
    }
    if m.italic {
        text = format!("*{text}*");
    }
    if m.bold {
        text = format!("**{text}**");
    }
    if m.underline {
        text = format!("<u>{text}</u>");
    }
    if m.small_caps {
        text = format!("<span class=\"smallcaps\">{text}</span>");
    }
    if m.superscript {
        text = format!("<sup>{text}</sup>");
    }
    if m.subscript {
        text = format!("<sub>{text}</sub>");
    }
    if let Some(url) = &m.link {
        text = format!("[{text}]({url})");
    }
    text
}

fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '*' | '_' | '`' | '[' | ']' | '#' | '~' | '<' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Parses CommonMark into a new chapter.
pub fn from_markdown(markdown: &str) -> Result<ChapterDoc, DocError> {
    ChapterDoc::from_blocks(&parse_markdown(markdown))
}

fn parse_markdown(markdown: &str) -> Vec<BlockSpec> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_TABLES);

    let mut blocks: Vec<BlockSpec> = Vec::new();
    let mut current: Option<BlockSpec> = None;
    let mut marks = Marks::default();
    let mut list_stack: Vec<bool> = Vec::new(); // true = ordered
    let mut in_quote = 0usize;
    // Table state: rows are gathered until the table closes.
    let mut in_table = false;
    let mut table_rows: Vec<BlockSpec> = Vec::new();
    let mut table_row: Option<Vec<Vec<(String, Marks)>>> = None;
    let mut table_cell: Option<Vec<(String, Marks)>> = None;

    let flush = |current: &mut Option<BlockSpec>, blocks: &mut Vec<BlockSpec>| {
        if let Some(block) = current.take() {
            blocks.push(block);
        }
    };

    for event in Parser::new_ext(markdown, opts) {
        if matches!(&event, Event::Start(Tag::Table(_))) {
            flush(&mut current, &mut blocks);
            in_table = true;
            table_rows.clear();
            table_row = None;
            table_cell = None;
            continue;
        }
        if in_table {
            match event {
                Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                    table_row = Some(Vec::new());
                }
                Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => {
                    if let Some(cells) = table_row.take() {
                        table_rows.push(table_row_spec(cells));
                    }
                }
                Event::Start(Tag::TableCell) => table_cell = Some(Vec::new()),
                Event::End(TagEnd::TableCell) => {
                    if let (Some(cell), Some(row)) = (table_cell.take(), table_row.as_mut()) {
                        row.push(cell);
                    }
                }
                Event::Start(Tag::Emphasis) => marks.italic = true,
                Event::End(TagEnd::Emphasis) => marks.italic = false,
                Event::Start(Tag::Strong) => marks.bold = true,
                Event::End(TagEnd::Strong) => marks.bold = false,
                Event::Start(Tag::Strikethrough) => marks.strike = true,
                Event::End(TagEnd::Strikethrough) => marks.strike = false,
                Event::Start(Tag::Link { dest_url, .. }) => marks.link = Some(dest_url.to_string()),
                Event::End(TagEnd::Link) => marks.link = None,
                Event::Text(text) => {
                    if let Some(cell) = table_cell.as_mut() {
                        cell.push((text.replace('\u{00A0}', " "), marks.clone()));
                    }
                }
                Event::Code(text) => {
                    if let Some(cell) = table_cell.as_mut() {
                        let mut m = marks.clone();
                        m.code = true;
                        cell.push((text.to_string(), m));
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some(cell) = table_cell.as_mut() {
                        cell.push((" ".to_string(), marks.clone()));
                    }
                }
                Event::Html(html) | Event::InlineHtml(html) => match html.trim() {
                    "<u>" => marks.underline = true,
                    "</u>" => marks.underline = false,
                    _ => {}
                },
                Event::End(TagEnd::Table) => {
                    in_table = false;
                    blocks.append(&mut table_rows);
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Paragraph) => {
                if current.is_none() {
                    let kind = if in_quote > 0 {
                        BlockKind::Quote
                    } else {
                        BlockKind::Paragraph
                    };
                    current = Some((kind, 0, Vec::new(), None));
                }
            }
            Event::End(TagEnd::Paragraph)
            | Event::End(TagEnd::Heading(_))
            | Event::End(TagEnd::Item) => {
                flush(&mut current, &mut blocks);
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut current, &mut blocks);
                let kind = match level {
                    HeadingLevel::H1 => BlockKind::Heading1,
                    HeadingLevel::H2 => BlockKind::Heading2,
                    _ => BlockKind::Heading3,
                };
                current = Some((kind, 0, Vec::new(), None));
            }
            Event::Start(Tag::BlockQuote(_)) => in_quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => in_quote = in_quote.saturating_sub(1),
            Event::Start(Tag::List(start)) => {
                flush(&mut current, &mut blocks);
                list_stack.push(start.is_some());
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut current, &mut blocks);
                let ordered = list_stack.last().copied().unwrap_or(false);
                let kind = if ordered {
                    BlockKind::Ordered
                } else {
                    BlockKind::Bullet
                };
                let indent = list_stack.len().saturating_sub(1).min(6) as u8;
                current = Some((kind, indent, Vec::new(), None));
            }
            Event::TaskListMarker(done) => {
                if let Some(block) = current.as_mut() {
                    block.0 = if done {
                        BlockKind::TaskDone
                    } else {
                        BlockKind::Task
                    };
                }
            }
            Event::Start(Tag::Emphasis) => marks.italic = true,
            Event::End(TagEnd::Emphasis) => marks.italic = false,
            Event::Start(Tag::Strong) => marks.bold = true,
            Event::End(TagEnd::Strong) => marks.bold = false,
            Event::Start(Tag::Strikethrough) => marks.strike = true,
            Event::End(TagEnd::Strikethrough) => marks.strike = false,
            Event::Start(Tag::Link { dest_url, .. }) => marks.link = Some(dest_url.to_string()),
            Event::End(TagEnd::Link) => marks.link = None,
            Event::Text(text) => {
                let block =
                    current.get_or_insert_with(|| (BlockKind::Paragraph, 0, Vec::new(), None));
                block.2.push((text.replace('\u{00A0}', " "), marks.clone()));
            }
            Event::Code(text) => {
                let block =
                    current.get_or_insert_with(|| (BlockKind::Paragraph, 0, Vec::new(), None));
                let mut m = marks.clone();
                m.code = true;
                block.2.push((text.to_string(), m));
            }
            Event::SoftBreak => {
                if let Some(block) = current.as_mut() {
                    block.2.push((" ".to_string(), marks.clone()));
                }
            }
            Event::HardBreak => {
                // A hard line break ends a poem line; the next line continues as poem.
                if let Some(mut block) = current.take() {
                    block.0 = BlockKind::Poem;
                    blocks.push(block);
                }
                current = Some((BlockKind::Poem, 0, Vec::new(), None));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                // A standalone image is wrapped in a paragraph by pulldown;
                // drop that empty paragraph so we get one diagram block.
                let empty_paragraph = current.as_ref().is_some_and(|(kind, _, runs, _)| {
                    *kind == BlockKind::Paragraph && runs.is_empty()
                });
                if !empty_paragraph {
                    flush(&mut current, &mut blocks);
                }
                current = Some((
                    BlockKind::Diagram,
                    0,
                    Vec::new(),
                    Some(dest_url.to_string()),
                ));
            }
            Event::End(TagEnd::Image) => {
                // `to_markdown` writes "diagram" when a block has no caption.
                if let Some((kind, _, runs, _)) = current.as_mut()
                    && *kind == BlockKind::Diagram
                    && runs.len() == 1
                    && runs[0].0 == "diagram"
                {
                    runs.clear();
                }
            }
            Event::Rule => {
                flush(&mut current, &mut blocks);
                blocks.push((BlockKind::SceneBreak, 0, Vec::new(), None));
            }
            Event::Html(html) | Event::InlineHtml(html) => match html.trim() {
                "<u>" => marks.underline = true,
                "</u>" => marks.underline = false,
                _ => {}
            },
            _ => {}
        }
    }
    flush(&mut current, &mut blocks);
    // A paragraph ending with a hard break leaves an empty trailing poem line.
    if matches!(blocks.last(), Some((BlockKind::Poem, _, runs, _)) if runs.is_empty()) {
        blocks.pop();
    }
    blocks
}

fn table_row_spec(cells: Vec<Vec<(String, Marks)>>) -> BlockSpec {
    let mut runs = Vec::new();
    for (ix, cell) in cells.into_iter().enumerate() {
        if ix > 0 {
            runs.push(("\t".to_string(), Marks::default()));
        }
        runs.extend(cell);
    }
    (BlockKind::Table, 0, runs, None)
}

// ---------------------------------------------------------------------- HTML

/// Renders a chapter as an HTML fragment (for EPUB and the clipboard).
pub fn to_html(doc: &ChapterDoc) -> String {
    blocks_to_html(&doc.blocks())
}

pub fn blocks_to_html(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut open_list: Option<&'static str> = None;
    let mut in_stanza = false;
    let mut in_table = false;
    let mut table_row = 0usize;
    for block in blocks {
        if in_table && block.kind != BlockKind::Table {
            out.push_str("</table>\n");
            in_table = false;
        }
        let list_tag = match block.kind {
            BlockKind::Bullet | BlockKind::Task | BlockKind::TaskDone => Some("ul"),
            BlockKind::Ordered => Some("ol"),
            _ => None,
        };
        if open_list != list_tag {
            if let Some(tag) = open_list {
                out.push_str(&format!("</{tag}>\n"));
            }
            if let Some(tag) = list_tag {
                out.push_str(&format!("<{tag}>\n"));
            }
            open_list = list_tag;
        }
        if in_stanza && block.kind != BlockKind::Poem {
            out.push_str("</div>\n");
            in_stanza = false;
        }
        let inline = inline_html(block);
        match block.kind {
            BlockKind::Paragraph => out.push_str(&format!("<p>{inline}</p>\n")),
            BlockKind::Heading1 => out.push_str(&format!("<h1>{inline}</h1>\n")),
            BlockKind::Heading2 => out.push_str(&format!("<h2>{inline}</h2>\n")),
            BlockKind::Heading3 => out.push_str(&format!("<h3>{inline}</h3>\n")),
            BlockKind::Quote => {
                out.push_str(&format!("<blockquote><p>{inline}</p></blockquote>\n"))
            }
            BlockKind::Epigraph => out.push_str(&format!(
                "<blockquote class=\"epigraph\"><p>{inline}</p></blockquote>\n"
            )),
            BlockKind::Bullet | BlockKind::Ordered => out.push_str(&format!("<li>{inline}</li>\n")),
            BlockKind::Task => out.push_str(&format!("<li class=\"task\">&#9744; {inline}</li>\n")),
            BlockKind::TaskDone => {
                out.push_str(&format!("<li class=\"task done\">&#9745; {inline}</li>\n"))
            }
            BlockKind::SceneBreak => out.push_str("<p class=\"scene-break\">&#8258;</p>\n"),
            BlockKind::Rule => out.push_str("<hr>\n"),
            BlockKind::Table => {
                if !in_table {
                    out.push_str("<table>\n");
                    in_table = true;
                    table_row = 0;
                }
                let tag = if table_row == 0 { "th" } else { "td" };
                let cells: Vec<String> = table_cell_ranges(&block.text)
                    .iter()
                    .map(|range| cell_html(block, range))
                    .collect();
                out.push_str("<tr>");
                for cell in cells {
                    out.push_str(&format!("<{tag}>{cell}</{tag}>"));
                }
                out.push_str("</tr>\n");
                table_row += 1;
            }
            BlockKind::Diagram => {
                let path = block.image.as_deref().unwrap_or("");
                out.push_str(&format!(
                    "<img class=\"diagram\" src=\"{}\" alt=\"diagram\">\n",
                    escape_html(path)
                ));
            }
            BlockKind::SceneHeading => out.push_str(&format!(
                "<p class=\"sp-scene\">{}</p>\n",
                inline.to_uppercase()
            )),
            BlockKind::Action => out.push_str(&format!("<p class=\"sp-action\">{inline}</p>\n")),
            BlockKind::Character => out.push_str(&format!(
                "<p class=\"sp-character\">{}</p>\n",
                inline.to_uppercase()
            )),
            BlockKind::Parenthetical => out.push_str(&format!(
                "<p class=\"sp-parenthetical\">{}</p>\n",
                parenthesize(&inline)
            )),
            BlockKind::Dialogue => {
                out.push_str(&format!("<p class=\"sp-dialogue\">{inline}</p>\n"))
            }
            BlockKind::Transition => out.push_str(&format!(
                "<p class=\"sp-transition\">{}</p>\n",
                inline.to_uppercase()
            )),
            BlockKind::Shot => out.push_str(&format!(
                "<p class=\"sp-shot\">{}</p>\n",
                inline.to_uppercase()
            )),
            BlockKind::Poem => {
                if !in_stanza {
                    out.push_str("<div class=\"stanza\">\n");
                    in_stanza = true;
                }
                if block.text.trim().is_empty() {
                    out.push_str("</div>\n<div class=\"stanza\">\n");
                } else {
                    let lead = block.text.len() - block.text.trim_start_matches(' ').len();
                    out.push_str(&format!(
                        "<p class=\"line\">{}{}</p>\n",
                        "&#160;".repeat(lead),
                        inline.trim_start_matches(' ')
                    ));
                }
            }
        }
    }
    if in_table {
        out.push_str("</table>\n");
    }
    if let Some(tag) = open_list {
        out.push_str(&format!("</{tag}>\n"));
    }
    if in_stanza {
        out.push_str("</div>\n");
    }
    out
}

fn inline_html(block: &Block) -> String {
    let mut out = String::new();
    for span in &block.spans {
        out.push_str(&span_html(&block.text[span.range.clone()], &span.marks));
    }
    out
}

fn cell_html(block: &Block, range: &std::ops::Range<usize>) -> String {
    let mut out = String::new();
    for span in &block.spans {
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        if start < end {
            out.push_str(&span_html(&block.text[start..end], &span.marks));
        }
    }
    out
}

fn span_html(raw: &str, m: &Marks) -> String {
    let mut text = escape_html(raw).replace(LINE_BREAK, "<br>");
    if m.code {
        text = format!("<code>{text}</code>");
    }
    if m.strike {
        text = format!("<s>{text}</s>");
    }
    if m.underline {
        text = format!("<u>{text}</u>");
    }
    if m.italic {
        text = format!("<em>{text}</em>");
    }
    if m.bold {
        text = format!("<strong>{text}</strong>");
    }
    if m.small_caps {
        text = format!("<span class=\"smallcaps\">{text}</span>");
    }
    if m.superscript {
        text = format!("<sup>{text}</sup>");
    }
    if m.subscript {
        text = format!("<sub>{text}</sub>");
    }
    if let Some(url) = &m.link {
        text = format!("<a href=\"{}\">{text}</a>", escape_html(url));
    }
    text
}

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Plain text, one block per line, with list markers.
pub fn to_plain_text(doc: &ChapterDoc) -> String {
    let mut out = String::new();
    for block in doc.blocks() {
        let indent = "  ".repeat(block.indent as usize);
        match block.kind {
            BlockKind::Bullet => out.push_str(&format!("{indent}• ")),
            BlockKind::Task => out.push_str(&format!("{indent}☐ ")),
            BlockKind::TaskDone => out.push_str(&format!("{indent}☑ ")),
            BlockKind::SceneBreak => out.push('⁂'),
            BlockKind::Rule => out.push_str("———"),
            BlockKind::Diagram => out.push_str(&format!(
                "[diagram: {}]",
                block.image.as_deref().unwrap_or("")
            )),
            _ => {}
        }
        out.push_str(&block.text.replace(LINE_BREAK, "\n"));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Origin;

    #[test]
    fn soft_breaks_export_as_line_breaks() {
        let mut doc = ChapterDoc::new();
        doc.insert(0, "first", Origin::User).unwrap();
        doc.insert(5, &format!("{LINE_BREAK}second"), Origin::User)
            .unwrap();
        let markdown = to_markdown(&doc);
        assert!(markdown.contains("first  \nsecond"), "{markdown}");
        let html = to_html(&doc);
        assert!(html.contains("first<br>second"), "{html}");
        let plain = to_plain_text(&doc);
        assert!(plain.contains("first\nsecond"), "{plain}");
    }

    #[test]
    fn markdown_round_trip_basic() {
        let md = "# The Itch of Not Knowing\n\nCuriosity begins with **a little** knowledge and *wonder*.\n\n- one\n- two\n  - nested\n\n> A quote\n\n* * *\n\nLast with a [link](https://example.com).\n";
        let doc = from_markdown(md).unwrap();
        let blocks = doc.blocks();
        assert_eq!(blocks[0].kind, BlockKind::Heading1);
        assert_eq!(blocks[1].spans.iter().filter(|s| s.marks.bold).count(), 1);
        assert_eq!(blocks[2].kind, BlockKind::Bullet);
        assert_eq!(blocks[4].indent, 1);
        assert_eq!(blocks[5].kind, BlockKind::Quote);
        assert_eq!(blocks[6].kind, BlockKind::SceneBreak);
        let again = from_markdown(&to_markdown(&doc)).unwrap();
        assert_eq!(again.blocks(), blocks);
    }

    #[test]
    fn poem_lines_survive_markdown() {
        let mut doc = ChapterDoc::new();
        doc.insert(
            0,
            "I held a question like a stone\n        in the hour before sleep.",
            crate::Origin::User,
        )
        .unwrap();
        doc.set_block_kind(0..doc.max_offset(), BlockKind::Poem, crate::Origin::User)
            .unwrap();
        let md = to_markdown(&doc);
        let back = from_markdown(&md).unwrap();
        let lines: Vec<_> = back
            .blocks()
            .into_iter()
            .map(|b| (b.kind, b.text))
            .collect();
        assert_eq!(
            lines[0],
            (
                BlockKind::Poem,
                "I held a question like a stone".to_string()
            )
        );
        assert_eq!(
            lines[1],
            (
                BlockKind::Poem,
                "        in the hour before sleep.".to_string()
            )
        );
    }

    #[test]
    fn images_round_trip_as_diagram_blocks() {
        let doc = from_markdown("![A caption](figures/map.png)\n").unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(block.kind, BlockKind::Diagram);
        assert_eq!(block.image.as_deref(), Some("figures/map.png"));
        assert_eq!(block.text, "A caption");
        assert_eq!(
            from_markdown(&to_markdown(&doc)).unwrap().blocks(),
            doc.blocks()
        );
    }

    #[test]
    fn html_groups_lists_and_escapes() {
        let doc = from_markdown("- a & b\n- c\n\nText 1 < 2 & 3 > 2\n").unwrap();
        let html = to_html(&doc);
        assert!(html.contains("<ul>\n<li>a &amp; b</li>\n<li>c</li>\n</ul>"));
        assert!(html.contains("Text 1 &lt; 2 &amp; 3 &gt; 2"));
    }
}
