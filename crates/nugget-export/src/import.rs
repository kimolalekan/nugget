//! Importing a file as a new project: Markdown, plain text and Word for
//! books and audio/video scripts; Fountain, Final Draft and Highland for
//! screenplays.
//!
//! Reading a file gives an [`Imported`] (title, author, the template it suits
//! and its sections), so the caller can choose where to save it before
//! [`Imported::into_project`] writes the project.

use std::io::Read;
use std::path::Path;

use nugget_core::{
    AUDIO_VIDEO, CreateOptions, MatterChoice, Node, NodeKind, Project, Template, is_script,
};
use nugget_doc::{BlockKind, BlockSpec, ChapterDoc, LINE_BREAK, Marks, convert};

use crate::error::ExportError;

/// File types the New project screen can import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    Markdown,
    Text,
    Word,
    Fountain,
    FinalDraft,
    Highland,
}

impl ImportKind {
    /// The extensions offered in the open dialog, without dots.
    pub const EXTENSIONS: [&'static str; 8] = [
        "md", "markdown", "txt", "docx", "fountain", "spmd", "fdx", "highland",
    ];

    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "md" | "markdown" => Self::Markdown,
            "txt" | "text" => Self::Text,
            "docx" => Self::Word,
            "fountain" | "spmd" => Self::Fountain,
            "fdx" => Self::FinalDraft,
            "highland" => Self::Highland,
            _ => return None,
        })
    }

    /// Fountain, Final Draft and Highland are always screenplays.
    pub fn is_screenplay(self) -> bool {
        matches!(self, Self::Fountain | Self::FinalDraft | Self::Highland)
    }
}

/// A node's text, ready to save.
enum Body {
    Empty,
    Blocks(Vec<BlockSpec>),
    Doc(ChapterDoc),
}

struct Piece {
    kind: NodeKind,
    title: String,
    body: Body,
    children: Vec<Piece>,
}

impl Piece {
    fn new(kind: NodeKind, title: impl Into<String>) -> Self {
        Self {
            kind,
            title: title.into(),
            body: Body::Blocks(Vec::new()),
            children: Vec::new(),
        }
    }

    fn blocks(&mut self) -> &mut Vec<BlockSpec> {
        if !matches!(self.body, Body::Blocks(_)) {
            self.body = Body::Blocks(Vec::new());
        }
        match &mut self.body {
            Body::Blocks(blocks) => blocks,
            _ => unreachable!("body was just set to blocks"),
        }
    }

    fn is_empty(&self) -> bool {
        self.children.is_empty()
            && match &self.body {
                Body::Empty => true,
                Body::Blocks(blocks) => blocks.is_empty(),
                Body::Doc(doc) => doc.text().trim().is_empty(),
            }
    }
}

/// A file read and split into sections, not yet saved.
pub struct Imported {
    pub title: String,
    pub author: String,
    pub template: String,
    /// Script format for screenplays ("feature").
    pub format: Option<String>,
    pieces: Vec<Piece>,
}

impl Imported {
    /// How many top-level sections were found (chapters, scenes, segments).
    pub fn section_count(&self) -> usize {
        self.pieces
            .iter()
            .map(|piece| piece.children.len().max(1))
            .sum()
    }

    /// Writes the project at `path` (".nugget" is added if missing).
    pub fn into_project(self, path: &Path, author: &str) -> Result<Project, ExportError> {
        let template = Template::by_id(&self.template)?;
        let matter = MatterChoice {
            pages: Vec::new(),
            ..MatterChoice::from_defaults(&template.matter)
        };
        let author = if self.author.trim().is_empty() {
            author.to_string()
        } else {
            self.author.clone()
        };
        let mut project = Project::create(
            path,
            CreateOptions {
                title: self.title.clone(),
                author,
                template: self.template.clone(),
                use_parts: false,
                matter: Some(matter),
                format: self.format.clone(),
            },
        )?;
        project.book.nodes.clear();
        project.save()?;
        for piece in self.pieces {
            add_piece(&mut project, None, piece)?;
        }
        Ok(project)
    }
}

fn add_piece(
    project: &mut Project,
    parent: Option<nugget_core::Ulid>,
    piece: Piece,
) -> Result<(), ExportError> {
    let id = project.add_node(parent, None, Node::new(piece.kind, piece.title))?;
    match piece.body {
        Body::Empty => {}
        Body::Blocks(blocks) if blocks.is_empty() => {}
        Body::Blocks(blocks) => {
            let doc = ChapterDoc::from_blocks(&blocks).map_err(nugget_core::CoreError::from)?;
            project.save_doc(id, &doc)?;
        }
        Body::Doc(doc) => project.save_doc(id, &doc)?,
    }
    for child in piece.children {
        add_piece(project, Some(id), child)?;
    }
    Ok(())
}

fn import_error(message: impl Into<String>) -> ExportError {
    ExportError::Import(message.into())
}

/// Reads `path`. Books and audio/video scripts go into `chosen_template`
/// (the card picked on the New project screen); screenplay files always make
/// a screenplay, and so does plain text when Screenplay is picked.
pub fn read_import(path: &Path, chosen_template: &str) -> Result<Imported, ExportError> {
    let kind = ImportKind::from_path(path).ok_or_else(|| {
        import_error("Nugget can import Word, Markdown, plain text, Final Draft, Fountain and Highland files.")
    })?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Imported")
        .to_string();
    let bytes = std::fs::read(path)
        .map_err(|err| import_error(format!("Couldn't read the file: {err}")))?;
    let text = || {
        String::from_utf8_lossy(&bytes)
            .replace("\r\n", "\n")
            .replace('\r', "\n")
    };

    let screenplay = kind.is_screenplay()
        || (chosen_template == "screenplay"
            && matches!(kind, ImportKind::Text | ImportKind::Markdown));
    let mut imported = if screenplay {
        let source = match kind {
            ImportKind::FinalDraft => return Ok(with_fallback_title(read_fdx(&text())?, &stem)),
            ImportKind::Highland => highland_text(&bytes)?,
            _ => text(),
        };
        read_fountain(&source)
    } else {
        let template = if Template::by_id(chosen_template).is_ok() && !is_script(chosen_template)
            || chosen_template == AUDIO_VIDEO
        {
            chosen_template.to_string()
        } else {
            "nonfiction".to_string()
        };
        match kind {
            ImportKind::Word => read_docx(&bytes, &template)?,
            ImportKind::Markdown => read_markdown(&text(), &template),
            _ => read_text(&text(), &template),
        }
    };
    imported.pieces.retain(|piece| !piece.is_empty());
    if imported.pieces.is_empty() {
        return Err(import_error("The file has no text to import."));
    }
    Ok(with_fallback_title(imported, &stem))
}

fn with_fallback_title(mut imported: Imported, stem: &str) -> Imported {
    if imported.title.trim().is_empty() {
        imported.title = stem.to_string();
    }
    imported
}

// ------------------------------------------------------------------ books

fn plain_runs(text: &str) -> Vec<(String, Marks)> {
    vec![(text.to_string(), Marks::default())]
}

fn block(kind: BlockKind, text: &str) -> BlockSpec {
    (kind, 0, plain_runs(text), None)
}

/// Collects headings and paragraphs into chapters (or poems, or segments).
struct BookBuilder {
    template: String,
    unit: NodeKind,
    pieces: Vec<Piece>,
}

impl BookBuilder {
    fn new(template: &str) -> Self {
        let unit = if template == AUDIO_VIDEO {
            NodeKind::Section
        } else {
            Template::by_id(template)
                .map(|t| t.unit_kind())
                .unwrap_or(NodeKind::Chapter)
        };
        Self {
            template: template.to_string(),
            unit,
            pieces: Vec::new(),
        }
    }

    fn heading(&mut self, title: &str) {
        self.pieces.push(Piece::new(self.unit, title.trim()));
    }

    fn current(&mut self) -> &mut Piece {
        if self.pieces.is_empty() {
            let title = match self.unit {
                NodeKind::Poem => "Untitled",
                NodeKind::Section => "Segment 1",
                _ => "Chapter 1",
            };
            self.pieces.push(Piece::new(self.unit, title));
        }
        let last = self.pieces.len() - 1;
        &mut self.pieces[last]
    }

    /// A paragraph of prose (lines joined), a script line, or a poem's lines.
    fn paragraph(&mut self, runs: Vec<(String, Marks)>) {
        let text: String = runs.iter().map(|(run, _)| run.as_str()).collect();
        if text.trim().is_empty() {
            return;
        }
        if self.template == AUDIO_VIDEO {
            let blocks = script_line(&text);
            self.current().blocks().extend(blocks);
        } else if self.unit == NodeKind::Poem {
            let piece = self.current();
            if !piece.blocks().is_empty() {
                piece.blocks().push(block(BlockKind::Poem, ""));
            }
            for line in text.split(['\n', LINE_BREAK]) {
                piece.blocks().push(block(BlockKind::Poem, line.trim_end()));
            }
        } else {
            let runs = runs
                .into_iter()
                .map(|(run, marks)| (run.replace(['\n', LINE_BREAK], " "), marks))
                .collect();
            self.current()
                .blocks()
                .push((BlockKind::Paragraph, 0, runs, None));
        }
    }
}

/// "HOST: Welcome back" → speaker and line; "[music]" → a cue; "(warmly)"
/// → delivery; anything else is spoken.
fn script_line(text: &str) -> Vec<BlockSpec> {
    let text = text.trim();
    if text.starts_with('[') && text.ends_with(']') && !text[1..].contains('[') {
        return vec![block(BlockKind::Action, &text[1..text.len() - 1])];
    }
    if text.starts_with('(') && text.ends_with(')') {
        return vec![block(BlockKind::Parenthetical, &text[1..text.len() - 1])];
    }
    if let Some((speaker, line)) = text.split_once(':') {
        let speaker = speaker.trim();
        let looks_like_name = !speaker.is_empty()
            && speaker.chars().count() <= 30
            && speaker.chars().next().is_some_and(char::is_alphabetic)
            && speaker
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '\'' | '-'))
            && speaker.split_whitespace().count() <= 3;
        if looks_like_name && !line.trim().is_empty() {
            return vec![
                block(BlockKind::Character, &speaker.to_uppercase()),
                block(BlockKind::Dialogue, line.trim()),
            ];
        }
    }
    vec![block(BlockKind::Dialogue, text)]
}

fn finish(builder: BookBuilder, title: String) -> Imported {
    Imported {
        title,
        author: String::new(),
        format: (builder.template == AUDIO_VIDEO).then(|| "podcast".to_string()),
        template: builder.template,
        pieces: builder.pieces,
    }
}

/// Markdown: `#` headings start chapters. When the file opens with a single
/// `#` title and uses `##` for chapters, the `#` line is the book's title.
fn read_markdown(text: &str, template: &str) -> Imported {
    let headings = |level: usize| {
        let marker = format!("{} ", "#".repeat(level));
        text.lines()
            .filter(|line| line.starts_with(&marker))
            .count()
    };
    let (title, level) = if headings(1) == 1 && headings(2) > 0 {
        let title = text
            .lines()
            .find_map(|line| line.strip_prefix("# "))
            .unwrap_or_default()
            .trim()
            .to_string();
        (title, 2)
    } else {
        (String::new(), 1)
    };
    let marker = format!("{} ", "#".repeat(level));

    let mut builder = BookBuilder::new(template);
    let prose = builder.unit != NodeKind::Poem && template != AUDIO_VIDEO;
    let mut chunk = String::new();
    let mut chunk_title: Option<String> = None;
    let mut in_fence = false;
    let flush = |builder: &mut BookBuilder, chunk: &mut String, chunk_title: Option<String>| {
        if chunk.trim().is_empty() && chunk_title.is_none() {
            chunk.clear();
            return;
        }
        if let Some(title) = chunk_title {
            builder.heading(&title);
        }
        if prose {
            let doc = convert::from_markdown(chunk).unwrap_or_default();
            builder.current().body = Body::Doc(doc);
        } else {
            for paragraph in chunk.split("\n\n") {
                builder.paragraph(plain_runs(paragraph.trim_matches('\n')));
            }
        }
        chunk.clear();
    };
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if level == 2 && line.starts_with("# ") && !in_fence {
            continue;
        }
        if !in_fence && line.starts_with(&marker) {
            flush(&mut builder, &mut chunk, chunk_title.take());
            chunk_title = Some(line[marker.len()..].trim().to_string());
            continue;
        }
        chunk.push_str(line);
        chunk.push('\n');
    }
    flush(&mut builder, &mut chunk, chunk_title.take());
    finish(builder, title)
}

/// Lines like "Chapter 3", "PART TWO" or "Prologue" start a chapter.
fn is_chapter_line(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.chars().count() > 60 {
        return false;
    }
    let first = line
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    matches!(
        first.as_str(),
        "chapter"
            | "part"
            | "prologue"
            | "epilogue"
            | "introduction"
            | "preface"
            | "foreword"
            | "afterword"
    )
}

/// Plain text: blank lines separate paragraphs.
fn read_text(text: &str, template: &str) -> Imported {
    let mut builder = BookBuilder::new(template);
    for paragraph in text.split("\n\n") {
        let paragraph = paragraph.trim_matches('\n');
        let mut lines = paragraph.lines();
        if let Some(first) = lines.clone().next()
            && is_chapter_line(first)
            && template != AUDIO_VIDEO
        {
            lines.next();
            builder.heading(first);
            let rest: Vec<&str> = lines.collect();
            if !rest.is_empty() {
                builder.paragraph(plain_runs(&rest.join("\n")));
            }
            continue;
        }
        builder.paragraph(plain_runs(paragraph));
    }
    finish(builder, String::new())
}

/// Word: Title style names the book; Heading 1 starts a chapter; bold and
/// italic are kept.
fn read_docx(bytes: &[u8], template: &str) -> Result<Imported, ExportError> {
    use docx_rs::{DocumentChild, ParagraphChild, RunChild};
    let docx = docx_rs::read_docx(bytes)
        .map_err(|err| import_error(format!("Couldn't read the Word file: {err}")))?;
    let mut builder = BookBuilder::new(template);
    let mut title = String::new();
    for child in &docx.document.children {
        let DocumentChild::Paragraph(paragraph) = child else {
            continue;
        };
        let mut runs: Vec<(String, Marks)> = Vec::new();
        let collect = |run: &docx_rs::Run, runs: &mut Vec<(String, Marks)>| {
            let marks = Marks {
                bold: run.run_property.bold.is_some(),
                italic: run.run_property.italic.is_some(),
                ..Marks::default()
            };
            let mut text = String::new();
            for part in &run.children {
                match part {
                    RunChild::Text(t) => text.push_str(&t.text),
                    RunChild::Tab(_) => text.push(' '),
                    RunChild::Break(_) => text.push(LINE_BREAK),
                    _ => {}
                }
            }
            if !text.is_empty() {
                runs.push((text, marks));
            }
        };
        for part in &paragraph.children {
            match part {
                ParagraphChild::Run(run) => collect(run, &mut runs),
                ParagraphChild::Hyperlink(link) => {
                    for inner in &link.children {
                        if let ParagraphChild::Run(run) = inner {
                            collect(run, &mut runs);
                        }
                    }
                }
                _ => {}
            }
        }
        let text: String = runs.iter().map(|(run, _)| run.as_str()).collect();
        let style = paragraph
            .property
            .style
            .as_ref()
            .map(|style| style.val.to_ascii_lowercase().replace(' ', ""))
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        match style.as_str() {
            "title" if title.is_empty() => title = text.trim().to_string(),
            "heading1" => builder.heading(&text),
            "heading2" | "heading3"
                if builder.unit != NodeKind::Poem && template != AUDIO_VIDEO =>
            {
                let kind = if style == "heading2" {
                    BlockKind::Heading2
                } else {
                    BlockKind::Heading3
                };
                builder.current().blocks().push(block(kind, text.trim()));
            }
            _ => builder.paragraph(runs),
        }
    }
    Ok(finish(builder, title))
}

// ------------------------------------------------------------- screenplays

/// Acts and scenes as a script is read.
struct ScriptBuilder {
    pieces: Vec<Piece>,
    in_act: bool,
}

impl ScriptBuilder {
    fn act(&mut self, title: &str) {
        let mut act = Piece::new(NodeKind::Act, title.trim());
        act.body = Body::Empty;
        self.pieces.push(act);
        self.in_act = true;
    }

    fn scene(&mut self, heading: &str) {
        let piece = Piece::new(NodeKind::Scene, scene_title(heading));
        match self.pieces.last_mut() {
            Some(act) if self.in_act => act.children.push(piece),
            _ => self.pieces.push(piece),
        }
        self.push(BlockKind::SceneHeading, heading);
    }

    fn current(&mut self) -> &mut Piece {
        let needs_scene = match self.pieces.last() {
            None => true,
            Some(last) if self.in_act => last.children.is_empty(),
            Some(_) => false,
        };
        if needs_scene {
            let piece = Piece::new(NodeKind::Scene, "Opening");
            match self.pieces.last_mut() {
                Some(act) if self.in_act => act.children.push(piece),
                _ => self.pieces.push(piece),
            }
        }
        let last = self.pieces.last_mut().expect("a piece was just ensured");
        if self.in_act {
            last.children.last_mut().expect("a scene was just ensured")
        } else {
            last
        }
    }

    fn push(&mut self, kind: BlockKind, text: &str) {
        self.current().blocks().push(block(kind, text.trim()));
    }

    /// Adds a line to the last action or dialogue block.
    fn continue_last(&mut self, kind: BlockKind, text: &str, separator: char) {
        let blocks = self.current().blocks();
        if let Some((last_kind, _, runs, _)) = blocks.last_mut()
            && *last_kind == kind
            && let Some((run, _)) = runs.last_mut()
        {
            run.push(separator);
            run.push_str(text.trim());
            return;
        }
        blocks.push(block(kind, text.trim()));
    }

    fn into_imported(self, title: String, author: String) -> Imported {
        Imported {
            title,
            author,
            template: "screenplay".into(),
            format: Some("feature".into()),
            pieces: self.pieces,
        }
    }
}

/// "INT. KITCHEN – NIGHT" → "Kitchen – night".
fn scene_title(heading: &str) -> String {
    let upper = heading.trim().to_uppercase();
    let rest = [
        "INT./EXT.",
        "INT/EXT.",
        "I/E.",
        "INT.",
        "EXT.",
        "EST.",
        "INT ",
        "EXT ",
    ]
    .iter()
    .find_map(|prefix| upper.strip_prefix(prefix))
    .unwrap_or(&upper)
    .trim();
    let mut chars = rest.chars();
    match chars.next() {
        Some(first) => first.to_string() + &chars.as_str().to_lowercase(),
        None => "Scene".into(),
    }
}

fn is_scene_heading(line: &str) -> bool {
    let upper = line.trim().to_uppercase();
    ["INT.", "EXT.", "EST.", "INT/EXT", "I/E", "INT ", "EXT "]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

fn is_upper_line(line: &str) -> bool {
    line.chars().any(char::is_alphabetic) && !line.chars().any(char::is_lowercase)
}

/// Removes Fountain notes `[[…]]`, boneyard `/* … */` and emphasis stars.
fn fountain_clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let note = rest.find("[[");
        let bone = rest.find("/*");
        let (start, close) = match (note, bone) {
            (Some(n), Some(b)) if b < n => (b, "*/"),
            (Some(n), _) => (n, "]]"),
            (None, Some(b)) => (b, "*/"),
            (None, None) => break,
        };
        out.push_str(&rest[..start]);
        match rest[start + 2..].find(close) {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.replace('*', "")
}

/// Fountain (fountain.io): a title page of `Key: value` lines, then the
/// script. Forced elements (`.`, `!`, `@`, `>`) and `#` acts are understood.
fn read_fountain(source: &str) -> Imported {
    let source = source.replace("\r\n", "\n");
    let mut title = String::new();
    let mut author = String::new();
    let mut body = source.as_str();

    // Title page: only when the first line is "Key: value".
    let first = source.lines().next().unwrap_or_default();
    if first.contains(':') && !first.starts_with(' ') && !is_scene_heading(first) {
        let end = source.find("\n\n").unwrap_or(source.len());
        let mut key = String::new();
        for line in source[..end].lines() {
            let value = if let Some((k, v)) = line
                .split_once(':')
                .filter(|_| !line.starts_with([' ', '\t']))
            {
                key = k.trim().to_lowercase();
                v.trim()
            } else {
                line.trim()
            };
            let value = value.replace(['*', '_'], "");
            if value.is_empty() {
                continue;
            }
            match key.as_str() {
                "title" if title.is_empty() => title = value,
                "title" => title = format!("{title} {value}"),
                "author" | "authors" if author.is_empty() => author = value,
                _ => {}
            }
        }
        body = &source[end.min(source.len())..];
    }

    let text = fountain_clean(body);
    let lines: Vec<&str> = text.lines().collect();
    let mut script = ScriptBuilder {
        pieces: Vec::new(),
        in_act: false,
    };
    let mut previous_blank = true;
    let mut in_dialogue = false;
    let mut last_action = false;
    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            previous_blank = true;
            in_dialogue = false;
            last_action = false;
            continue;
        }
        let next_blank = lines
            .get(index + 1)
            .is_none_or(|next| next.trim().is_empty());
        if in_dialogue {
            if trimmed.starts_with('(') && trimmed.ends_with(')') {
                script.push(BlockKind::Parenthetical, &trimmed[1..trimmed.len() - 1]);
            } else {
                let continues = script
                    .current()
                    .blocks()
                    .last()
                    .is_some_and(|(kind, ..)| *kind == BlockKind::Dialogue);
                if continues {
                    script.continue_last(BlockKind::Dialogue, trimmed, ' ');
                } else {
                    script.push(BlockKind::Dialogue, trimmed);
                }
            }
            previous_blank = false;
            continue;
        }
        if let Some(act) = trimmed.strip_prefix('#') {
            script.act(act.trim_start_matches('#'));
        } else if trimmed.starts_with('=') {
            // Synopses and page breaks aren't printed.
        } else if let Some(action) = trimmed.strip_prefix('!') {
            script.push(BlockKind::Action, action);
            last_action = true;
        } else if let Some(name) = trimmed.strip_prefix('@') {
            script.push(BlockKind::Character, name.trim_end_matches('^').trim());
            in_dialogue = true;
        } else if trimmed.starts_with('.') && !trimmed.starts_with("..") {
            script.scene(&trimmed[1..]);
        } else if trimmed.starts_with('>') && trimmed.ends_with('<') {
            script.push(BlockKind::Action, trimmed.trim_matches(['>', '<', ' ']));
        } else if let Some(transition) = trimmed.strip_prefix('>') {
            script.push(BlockKind::Transition, transition);
        } else if previous_blank && is_scene_heading(trimmed) {
            script.scene(trimmed);
        } else if previous_blank && is_upper_line(trimmed) && trimmed.ends_with("TO:") {
            script.push(BlockKind::Transition, trimmed);
        } else if previous_blank
            && !next_blank
            && is_upper_line(trimmed.split('(').next().unwrap_or(trimmed))
        {
            script.push(BlockKind::Character, trimmed.trim_end_matches('^').trim());
            in_dialogue = true;
        } else if last_action && !previous_blank {
            script.continue_last(BlockKind::Action, trimmed, LINE_BREAK);
        } else if trimmed.starts_with('~') {
            script.push(BlockKind::Action, trimmed.trim_start_matches('~'));
            last_action = true;
        } else {
            script.push(BlockKind::Action, trimmed);
            last_action = true;
        }
        previous_blank = false;
    }
    script.into_imported(title, author)
}

/// Highland files are zip archives holding the script as Fountain.
fn highland_text(bytes: &[u8]) -> Result<String, ExportError> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|err| import_error(format!("Couldn't open the Highland file: {err}")))?;
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    let rank = |name: &str| {
        let lower = name.to_lowercase();
        if lower.ends_with(".fountain") {
            0
        } else if lower.ends_with("text.md") || lower.ends_with(".md") {
            1
        } else if lower.ends_with(".txt") {
            2
        } else {
            3
        }
    };
    let name = names
        .iter()
        .filter(|name| rank(name) < 3)
        .min_by_key(|name| rank(name))
        .ok_or_else(|| import_error("The Highland file has no script inside."))?;
    let mut file = archive
        .by_name(name)
        .map_err(|err| import_error(format!("Couldn't read the Highland file: {err}")))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|err| import_error(format!("Couldn't read the Highland file: {err}")))?;
    Ok(text)
}

/// Final Draft (.fdx): paragraphs carry their element type.
fn read_fdx(source: &str) -> Result<Imported, ExportError> {
    let xml = roxmltree::Document::parse(source)
        .map_err(|err| import_error(format!("Couldn't read the Final Draft file: {err}")))?;
    let root = xml.root_element();
    let paragraph_text = |node: roxmltree::Node| -> String {
        node.descendants()
            .filter(|n| n.has_tag_name("Text"))
            .filter_map(|n| n.text())
            .collect::<String>()
    };
    let mut script = ScriptBuilder {
        pieces: Vec::new(),
        in_act: false,
    };
    if let Some(content) = root.children().find(|n| n.has_tag_name("Content")) {
        for paragraph in content.children().filter(|n| n.has_tag_name("Paragraph")) {
            let text = paragraph_text(paragraph);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            match paragraph.attribute("Type").unwrap_or("Action") {
                "Scene Heading" => script.scene(text),
                "New Act" | "End of Act" if paragraph.attribute("Type") == Some("New Act") => {
                    script.act(text)
                }
                "End of Act" => {}
                "Character" => script.push(BlockKind::Character, text),
                "Parenthetical" => {
                    script.push(BlockKind::Parenthetical, text.trim_matches(['(', ')']))
                }
                "Dialogue" => script.push(BlockKind::Dialogue, text),
                "Transition" => script.push(BlockKind::Transition, text),
                "Shot" => script.push(BlockKind::Shot, text),
                _ => script.push(BlockKind::Action, text),
            }
        }
    }
    let mut title = String::new();
    let mut author = String::new();
    if let Some(page) = root.children().find(|n| n.has_tag_name("TitlePage")) {
        let lines: Vec<String> = page
            .descendants()
            .filter(|n| n.has_tag_name("Paragraph"))
            .map(|p| paragraph_text(p).trim().to_string())
            .filter(|line| !line.is_empty())
            .collect();
        title = lines.first().cloned().unwrap_or_default();
        if let Some(by) = lines.iter().position(|line| {
            let lower = line.to_lowercase();
            lower == "by" || lower.ends_with(" by")
        }) {
            author = lines.get(by + 1).cloned().unwrap_or_default();
        }
    }
    if script.pieces.is_empty() {
        return Err(import_error("The Final Draft file has no script text."));
    }
    let mut imported = script.into_imported(title_case(&title), author);
    imported.pieces.retain(|piece| !piece.is_empty());
    Ok(imported)
}

/// Script title pages are in capitals; book titles aren't.
fn title_case(title: &str) -> String {
    if !is_upper_line(title) {
        return title.to_string();
    }
    title
        .split_whitespace()
        .map(|word| {
            let lower = word.to_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(piece: &Piece) -> Vec<BlockKind> {
        match &piece.body {
            Body::Blocks(blocks) => blocks.iter().map(|(kind, ..)| *kind).collect(),
            _ => Vec::new(),
        }
    }

    fn text_of(piece: &Piece, index: usize) -> String {
        match &piece.body {
            Body::Blocks(blocks) => blocks[index].2.iter().map(|(t, _)| t.as_str()).collect(),
            _ => String::new(),
        }
    }

    const FOUNTAIN: &str = "Title: **NUMBER 12**\nAuthor: A. Writer\n\n# Act One\n\nINT. KITCHEN - NIGHT\n\nAda drops the cup.\nIt shatters.\n\nADA\n(whispering)\nI didn't\nbreak it. [[a note]]\n\nCUT TO:\n\n.FLASHBACK\n\n@McCLANE\nYippee.\n";

    #[test]
    fn fountain_reads_title_page_acts_and_elements() {
        let imported = read_fountain(FOUNTAIN);
        assert_eq!(imported.title, "NUMBER 12");
        assert_eq!(imported.author, "A. Writer");
        assert_eq!(imported.pieces.len(), 1);
        let act = &imported.pieces[0];
        assert_eq!(act.kind, NodeKind::Act);
        assert_eq!(act.children.len(), 2);
        let scene = &act.children[0];
        assert_eq!(scene.title, "Kitchen - night");
        assert_eq!(
            kinds(scene),
            vec![
                BlockKind::SceneHeading,
                BlockKind::Action,
                BlockKind::Character,
                BlockKind::Parenthetical,
                BlockKind::Dialogue,
                BlockKind::Transition,
            ]
        );
        assert_eq!(
            text_of(scene, 1),
            format!("Ada drops the cup.{LINE_BREAK}It shatters.")
        );
        assert_eq!(text_of(scene, 4), "I didn't break it.");
        assert_eq!(
            kinds(&act.children[1]),
            vec![
                BlockKind::SceneHeading,
                BlockKind::Character,
                BlockKind::Dialogue
            ]
        );
    }

    #[test]
    fn fdx_round_trips_our_own_export() {
        let source = r#"<?xml version="1.0"?><FinalDraft DocumentType="Script" Version="5"><Content>
<Paragraph Type="Scene Heading"><Text>INT. KITCHEN – NIGHT</Text></Paragraph>
<Paragraph Type="Action"><Text>Ada drops </Text><Text>the cup.</Text></Paragraph>
<Paragraph Type="Character"><Text>ADA</Text></Paragraph>
<Paragraph Type="Parenthetical"><Text>(whispering)</Text></Paragraph>
<Paragraph Type="Dialogue"><Text>I didn't break it.</Text></Paragraph>
</Content><TitlePage><Content>
<Paragraph Alignment="Center"><Text>NUMBER 12</Text></Paragraph>
<Paragraph Alignment="Center"><Text>Written by</Text></Paragraph>
<Paragraph Alignment="Center"><Text>A. Writer</Text></Paragraph>
</Content></TitlePage></FinalDraft>"#;
        let imported = read_fdx(source).unwrap();
        assert_eq!(imported.title, "Number 12");
        assert_eq!(imported.author, "A. Writer");
        let scene = &imported.pieces[0];
        assert_eq!(text_of(scene, 1), "Ada drops the cup.");
        assert_eq!(text_of(scene, 3), "whispering");
    }

    #[test]
    fn markdown_uses_hash_title_and_double_hash_chapters() {
        let md = "# The Book\n\nIntro text.\n\n## One\n\nFirst *chapter*.\n\n## Two\n\nSecond.\n";
        let imported = read_markdown(md, "nonfiction");
        assert_eq!(imported.title, "The Book");
        let titles: Vec<&str> = imported.pieces.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["Chapter 1", "One", "Two"]);
    }

    #[test]
    fn text_finds_chapters_and_poems_keep_lines() {
        let imported = read_text(
            "Chapter 1\n\nIt began.\nStill.\n\nCHAPTER TWO\n\nThen.",
            "fiction",
        );
        assert_eq!(imported.pieces.len(), 2);
        assert_eq!(imported.pieces[1].title, "CHAPTER TWO");
        assert_eq!(text_of(&imported.pieces[0], 0), "It began. Still.");

        let poems = read_text("Roses are red\nViolets are blue\n\nSecond stanza", "poem");
        assert_eq!(kinds(&poems.pieces[0]), vec![BlockKind::Poem; 4]);
    }

    #[test]
    fn audio_scripts_split_speakers_and_cues() {
        let imported = read_text(
            "Host: Welcome back.\n\n[Music up]\n\n(laughing)\n\nNarration with no speaker.",
            AUDIO_VIDEO,
        );
        assert_eq!(imported.format.as_deref(), Some("podcast"));
        assert_eq!(
            kinds(&imported.pieces[0]),
            vec![
                BlockKind::Character,
                BlockKind::Dialogue,
                BlockKind::Action,
                BlockKind::Parenthetical,
                BlockKind::Dialogue,
            ]
        );
        assert_eq!(text_of(&imported.pieces[0], 0), "HOST");
    }

    #[test]
    fn highland_reads_the_fountain_inside() {
        use std::io::Write;
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            zip.start_file(
                "Script.textbundle/text.fountain",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(FOUNTAIN.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let text = highland_text(buffer.get_ref()).unwrap();
        assert!(text.starts_with("Title:"));
    }

    #[test]
    fn import_writes_a_project() {
        let dir = std::env::temp_dir().join(format!(
            "nugget-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Number 12.fountain");
        std::fs::write(&file, FOUNTAIN).unwrap();
        let imported = read_import(&file, "nonfiction").unwrap();
        assert_eq!(imported.template, "screenplay");
        let project = imported
            .into_project(&dir.join("Number 12"), "Someone")
            .unwrap();
        assert_eq!(project.book.author, "A. Writer");
        assert_eq!(project.book.nodes.len(), 1);
        let scene = &project.book.nodes[0].children[0];
        let doc = project.load_doc(scene.id).unwrap();
        assert!(doc.text().contains("Ada drops the cup."));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
