//! Layout and painting of a chapter: one custom GPUI element that lays out
//! every block as wrapped text, paints selection, caret and decorations, and
//! registers the editor as the platform input handler (IME, dictation).

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AvailableSpace, BorderStyle, Bounds, ContentMask, ElementId, ElementInputHandler, Entity,
    Font, FontFeatures, FontStyle, FontWeight, GlobalElementId, Hsla, ImageAssetLoader,
    InspectorElementId, LayoutId, ObjectFit, Pixels, Point, RenderImage, Resource, ShapedLine,
    SharedString, Size, StrikethroughStyle, Style, TextAlign, TextRun, UnderlineStyle, Window,
    fill, font, outline, point, px, relative, size,
};
use nugget_doc::{Block, BlockKind, LINE_BREAK, Marks, Span, table_cell_ranges, tags};

use crate::editor::ChapterEditor;
use crate::style::{BlockMetrics, EditorStyle, EditorTheme};

/// A range of the chapter drawn with extra styling.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    /// Byte range in the chapter's flat text.
    pub range: Range<usize>,
    pub kind: DecorationKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DecorationKind {
    /// Wavy underline from the spellchecker.
    Misspelling,
    /// IME composition text.
    Marked,
    /// A background highlight (search hits, AI suggestions, comments).
    Highlight(Hsla),
}

/// One cell of a pipe-delimited table row, shaped inside its column.
pub(crate) struct TableCellLayout {
    /// Local byte range of the cell's text within the block.
    pub range: Range<usize>,
    /// x offset of the cell's text inside the block, relative to the element.
    pub x: Pixels,
    /// Width the cell text may occupy before it wraps.
    pub width: Pixels,
    pub line: gpui::WrappedLine,
    pub line_starts: Vec<usize>,
}

/// A table row laid out as a grid of cells.
pub(crate) struct TableRowLayout {
    pub cells: Vec<TableCellLayout>,
    /// The first row of a table run is its header.
    pub header: bool,
    /// Width of one column, so hit-testing uses exact boundaries.
    pub column_width: Pixels,
}

/// One hard line inside a block, plus its wrapped layout.
pub(crate) struct TextSegment {
    /// Local byte offset where this line starts.
    pub start: usize,
    /// Local byte offset just past this line's text (before the newline).
    pub end: usize,
    /// Number of visual (wrapped) lines before this segment.
    pub visual_start: usize,
    pub line: gpui::WrappedLine,
}

/// One block, laid out.
pub(crate) struct BlockLayout {
    /// Byte range of the block's text in the chapter.
    pub range: Range<usize>,
    pub kind: BlockKind,
    /// Top of the whole block (image included), relative to the element.
    pub top: Pixels,
    /// Top-left of the text, relative to the element. For diagrams this is
    /// below the picture, where the caption sits.
    pub origin: Point<Pixels>,
    pub metrics: BlockMetrics,
    /// The block's hard lines. Soft breaks become separate segments.
    pub segments: Vec<TextSegment>,
    /// Local byte offsets where each visual line starts.
    pub line_starts: Vec<usize>,
    pub height: Pixels,
    pub marker: Option<(ShapedLine, Point<Pixels>)>,
    pub text_len: usize,
    /// Image/diagram path for a [`BlockKind::Diagram`] block.
    pub image: Option<String>,
    /// Height of the picture area for a diagram, if any.
    pub image_height: Option<Pixels>,
    /// Cells for a [`BlockKind::Table`] row.
    pub table: Option<TableRowLayout>,
    /// Recognised expression tags, as local byte ranges and canonical names.
    pub tags: Vec<(Range<usize>, &'static str)>,
    /// Left edge and width of the text column, used to centre text exactly
    /// where it is painted.
    pub column_left: Pixels,
    pub column_width: Pixels,
}

impl TableRowLayout {
    pub(crate) fn cell_containing(&self, local: usize) -> Option<&TableCellLayout> {
        self.cells
            .iter()
            .find(|cell| local >= cell.range.start && local <= cell.range.end)
            .or_else(|| {
                self.cells
                    .iter()
                    .rev()
                    .find(|cell| local >= cell.range.start)
            })
            .or_else(|| self.cells.first())
    }

    /// The cell under `x` (relative to the table's left edge). Columns are
    /// half-open intervals, so neighbouring cells never both claim a point.
    fn cell_at_x(&self, x: Pixels) -> Option<&TableCellLayout> {
        if self.cells.is_empty() {
            return None;
        }
        if self.column_width <= px(0.) {
            return self.cells.first();
        }
        let index = (x / self.column_width).floor();
        let index = if index < 0.0 {
            0
        } else {
            (index as usize).min(self.cells.len() - 1)
        };
        self.cells.get(index)
    }
}

impl BlockLayout {
    pub fn bottom(&self) -> Pixels {
        self.top + self.height
    }

    /// Left edge of the drawn text. Centred blocks are offset from the column
    /// left by half the spare width, exactly as painting aligns them.
    pub fn text_left(&self) -> Pixels {
        if self.metrics.centered {
            self.column_left + ((self.column_width - self.line_width()).max(px(0.)) / 2.)
        } else {
            self.origin.x
        }
    }

    /// Width of the widest hard line.
    fn line_width(&self) -> Pixels {
        self.segments
            .iter()
            .map(|segment| segment.line.width())
            .fold(
                px(0.),
                |widest, width| {
                    if width > widest { width } else { widest }
                },
            )
    }

    fn segment_for_offset(&self, local: usize) -> Option<&TextSegment> {
        self.segments
            .iter()
            .rev()
            .find(|segment| local >= segment.start)
            .or_else(|| self.segments.first())
    }

    fn segment_for_y(&self, y: Pixels) -> Option<&TextSegment> {
        let lh = self.metrics.line_height;
        let mut chosen = self.segments.first()?;
        for segment in &self.segments {
            chosen = segment;
            let count = segment.line.wrap_boundaries().len() + 1;
            let start = lh * segment.visual_start as f32;
            if y < start + lh * count as f32 {
                break;
            }
        }
        Some(chosen)
    }

    /// Position of a local byte offset, relative to the element.
    pub fn point_for(&self, local: usize) -> Point<Pixels> {
        if let Some(table) = &self.table
            && let Some(cell) = table.cell_containing(local)
        {
            let sub = local.saturating_sub(cell.range.start).min(cell.range.len());
            let p = cell
                .line
                .position_for_index(sub, self.metrics.line_height)
                .unwrap_or_else(|| point(px(0.), px(0.)));
            return point(self.origin.x + cell.x + p.x, self.origin.y + p.y);
        }
        let local = local.min(self.text_len);
        let Some(segment) = self.segment_for_offset(local) else {
            return self.origin;
        };
        let index = local
            .saturating_sub(segment.start)
            .min(segment.end.saturating_sub(segment.start));
        let p = segment
            .line
            .position_for_index(index, self.metrics.line_height)
            .unwrap_or_else(|| point(px(0.), px(0.)));
        point(
            self.text_left() + p.x,
            self.origin.y + self.metrics.line_height * segment.visual_start as f32 + p.y,
        )
    }

    /// The local offset closest to a point relative to the element.
    pub fn offset_for(&self, p: Point<Pixels>) -> usize {
        let lh = self.metrics.line_height;
        if let Some(table) = &self.table
            && let Some(cell) = table.cell_at_x(p.x - self.origin.x)
        {
            let local = point(
                p.x - self.origin.x - cell.x,
                (p.y - self.origin.y).max(px(0.)),
            );
            let ix = cell
                .line
                .closest_index_for_position(local, lh)
                .unwrap_or_else(|ix| ix);
            return cell.range.start + ix.min(cell.range.len());
        }
        let Some(segment) = self.segment_for_y((p.y - self.origin.y).max(px(0.))) else {
            return 0;
        };
        let count = segment.line.wrap_boundaries().len() + 1;
        let local_y = (p.y - self.origin.y - lh * segment.visual_start as f32)
            .max(px(0.))
            .min(lh * count as f32 - px(1.));
        let ix = segment
            .line
            .closest_index_for_position(point(p.x - self.text_left(), local_y), lh)
            .unwrap_or_else(|ix| ix);
        segment.start + ix.min(segment.end.saturating_sub(segment.start))
    }

    /// Visual line index containing a local offset.
    pub fn visual_line_of(&self, local: usize) -> usize {
        self.line_starts
            .iter()
            .rposition(|start| *start <= local)
            .unwrap_or(0)
    }

    pub fn visual_line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts.get(line).copied().unwrap_or(0);
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text_len);
        start..end
    }
}

pub(crate) struct DocLayout {
    pub width: Pixels,
    pub doc_version: u64,
    pub deco_version: u64,
    pub column_left: Pixels,
    pub column_width: Pixels,
    pub blocks: Vec<BlockLayout>,
    pub height: Pixels,
}

impl DocLayout {
    pub fn block_index_for_offset(&self, offset: usize) -> usize {
        self.blocks
            .iter()
            .position(|b| offset <= b.range.end)
            .unwrap_or(self.blocks.len().saturating_sub(1))
    }

    pub fn point_for_offset(&self, offset: usize) -> Option<(Point<Pixels>, Pixels)> {
        let block = self.blocks.get(self.block_index_for_offset(offset))?;
        let local = offset.saturating_sub(block.range.start);
        Some((block.point_for(local), block.metrics.line_height))
    }

    pub fn offset_for_point(&self, p: Point<Pixels>) -> usize {
        let Some(first) = self.blocks.first() else {
            return 0;
        };
        if p.y < first.origin.y {
            return first.range.start + first.offset_for(point(p.x, first.origin.y));
        }
        for (ix, block) in self.blocks.iter().enumerate() {
            let next_top = self
                .blocks
                .get(ix + 1)
                .map(|n| n.top)
                .unwrap_or(self.height + px(10_000.));
            // The gap below a block belongs to it up to halfway to the next.
            let limit = block.bottom() + (next_top - block.bottom()) / 2.;
            if p.y < limit {
                return block.range.start + block.offset_for(p);
            }
        }
        let last = self.blocks.last().unwrap_or(first);
        last.range.start + last.offset_for(point(p.x, last.bottom()))
    }

    /// Rectangles covering exactly the drawn text in `range`, without the
    /// line-fill behaviour used for selections. Pills use this so a tag never
    /// paints across the rest of the line.
    pub(crate) fn text_rects(&self, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        if range.is_empty() {
            return rects;
        }
        for block in &self.blocks {
            if block.range.end < range.start || block.range.start > range.end {
                continue;
            }
            let s = range.start.max(block.range.start) - block.range.start;
            let e = range.end.min(block.range.end) - block.range.start;
            let lh = block.metrics.line_height;
            for line in 0..block.line_starts.len() {
                let lr = block.visual_line_range(line);
                if lr.end < s || lr.start > e {
                    continue;
                }
                let seg_s = s.max(lr.start);
                let seg_e = e.min(lr.end);
                if seg_s > seg_e {
                    continue;
                }
                let x1 = block.point_for(seg_s).x;
                let x2 = block.point_for(seg_e).x;
                if x2 <= x1 {
                    continue;
                }
                rects.push(Bounds::new(
                    point(x1, block.origin.y + lh * line as f32),
                    size(x2 - x1, lh),
                ));
            }
        }
        rects
    }

    /// Rectangles covering `range`, relative to the element.
    pub fn selection_rects(&self, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        if range.is_empty() {
            return rects;
        }
        let right = self.column_left + self.column_width;
        for block in &self.blocks {
            if block.range.end < range.start || block.range.start > range.end {
                continue;
            }
            let s = range.start.max(block.range.start) - block.range.start;
            let e = range.end.min(block.range.end) - block.range.start;
            if let Some(table) = &block.table {
                rects.extend(table_selection_rects(block, table, s, e));
                continue;
            }
            let runs_past_block = range.end > block.range.end;
            let lh = block.metrics.line_height;
            let text_left = block.text_left();
            let line_right = if block.metrics.centered {
                text_left + block.line_width()
            } else {
                right
            };
            for line in 0..block.line_starts.len() {
                let lr = block.visual_line_range(line);
                let last_line = line + 1 == block.line_starts.len();
                if lr.end < s || (lr.start > e && !(e == lr.start && s < e)) {
                    continue;
                }
                let seg_s = s.max(lr.start);
                let seg_e = e.min(lr.end);
                if seg_s > seg_e {
                    continue;
                }
                let x1 = if seg_s == lr.start && line > 0 {
                    text_left
                } else {
                    block.point_for(seg_s).x
                };
                let reaches_end = (seg_e >= lr.end && !last_line) || (last_line && runs_past_block);
                let x2 = if reaches_end {
                    line_right
                } else {
                    block.point_for(seg_e).x
                };
                if x2 <= x1 && !reaches_end {
                    continue;
                }
                let y = block.origin.y + lh * line as f32;
                rects.push(Bounds::new(point(x1, y), size((x2 - x1).max(px(4.)), lh)));
            }
        }
        rects
    }
}

/// Lays out a whole chapter at `width`.
pub(crate) fn layout_document(
    blocks: &[Block],
    decorations: &[Decoration],
    style: &EditorStyle,
    width: Pixels,
    window: &mut Window,
    image_sizes: &HashMap<String, (f32, f32)>,
) -> Vec<BlockLayout> {
    let column_width = px(style.max_width)
        .min(width - px(style.padding_x * 2.))
        .max(px(120.));
    let column_left = ((width - column_width) / 2.).max(px(style.padding_x));
    let mut y = px(style.padding_y);
    let mut out = Vec::with_capacity(blocks.len());
    // Number each ordered list per indent level, so nested lists restart at 1.
    let mut ordinals = [0usize; 16];
    // Column counts are shared by every row of a table so columns line up.
    let table_columns = table_run_columns(blocks);

    for (ix, block) in blocks.iter().enumerate() {
        let mut metrics = style.metrics(block.kind, block.indent);
        if block.kind == BlockKind::Diagram {
            metrics.font_size = metrics.font_size * 0.85;
            metrics.line_height = metrics.line_height * 0.8;
            // The picture spans the column; only the caption is centred.
            metrics.centered = true;
        }
        if ix > 0 {
            y += metrics.space_before;
        }
        let tag_ranges: Vec<(Range<usize>, &'static str)> = tags::occurrences(&block.text)
            .into_iter()
            .map(|occurrence| (occurrence.range, occurrence.tag.name))
            .collect();
        let level = (block.indent as usize).min(ordinals.len() - 1);
        match block.kind {
            BlockKind::Ordered => {
                for deeper in ordinals.iter_mut().skip(level + 1) {
                    *deeper = 0;
                }
                ordinals[level] += 1;
            }
            BlockKind::Bullet | BlockKind::Task | BlockKind::TaskDone => {
                for rest in ordinals.iter_mut().skip(level) {
                    *rest = 0;
                }
            }
            _ => ordinals = [0; 16],
        }
        let ordinal = ordinals[level];
        let text_left = column_left + metrics.inset;
        let wrap_width = (column_width - metrics.inset - metrics.right_inset).max(px(60.));

        if block.kind == BlockKind::Table {
            let columns = table_columns[ix].max(1);
            let column = column_width / columns as f32;
            let pad_x = px(10.);
            let pad_y = px(7.);
            let cell_width = (column - pad_x * 2.).max(px(16.));
            let header = (ix == 0 || blocks[ix - 1].kind != BlockKind::Table) && block.indent == 0;
            let ranges = table_cell_ranges(&block.text);
            let mut cells = Vec::with_capacity(ranges.len());
            let mut text_height = metrics.line_height;
            for (col, range) in ranges.iter().enumerate() {
                let cell_text = block.text[range.clone()].replace(LINE_BREAK, "\n");
                let spans = spans_within(block, range);
                let mut runs = build_runs_for(&cell_text, &spans, &[], style, &metrics);
                if header {
                    for run in &mut runs {
                        run.font.weight = FontWeight::BOLD;
                    }
                }
                let shaped = window
                    .text_system()
                    .shape_text(
                        SharedString::from(cell_text.to_string()),
                        metrics.font_size,
                        &runs,
                        Some(cell_width),
                        None,
                    )
                    .ok()
                    .and_then(|lines| lines.into_iter().next())
                    .unwrap_or_default();
                let line_starts = wrap_starts(&shaped);
                text_height = text_height.max(metrics.line_height * line_starts.len() as f32);
                cells.push(TableCellLayout {
                    range: range.clone(),
                    // Relative to the table's left edge (the block origin).
                    x: column * col as f32 + pad_x,
                    width: cell_width,
                    line: shaped,
                    line_starts,
                });
            }
            let height = text_height + pad_y * 2.;
            out.push(BlockLayout {
                range: block.range.clone(),
                kind: block.kind,
                top: y,
                origin: point(column_left, y + pad_y),
                metrics,
                segments: Vec::new(),
                line_starts: vec![0],
                height,
                marker: None,
                text_len: block.text.len(),
                image: None,
                image_height: None,
                table: Some(TableRowLayout {
                    cells,
                    header,
                    column_width: column,
                }),
                tags: tag_ranges,
                column_left,
                column_width: column_width,
            });
            y += height + metrics.space_after;
            continue;
        }

        let (display, runs) = if block.kind == BlockKind::SceneBreak {
            let text = "⁂".to_string();
            let run = run_for(&text, &Marks::default(), &[], style, &metrics, &style.theme);
            (text, vec![run])
        } else if block.kind == BlockKind::Rule {
            let text = " ".to_string();
            let run = run_for(&text, &Marks::default(), &[], style, &metrics, &style.theme);
            (text, vec![run])
        } else if block.kind == BlockKind::Diagram {
            if block.text.trim().is_empty() {
                // A faint, non-exported hint. `text_len` stays 0, so it is not
                // part of the document and typing replaces it.
                let text = "Add a caption".to_string();
                let mut run = run_for(&text, &Marks::default(), &[], style, &metrics, &style.theme);
                let mut faint = style.theme.muted;
                faint.a *= 0.65;
                run.color = faint;
                (text, vec![run])
            } else {
                (block.text.clone(), build_runs(block, &[], style, &metrics))
            }
        } else if block.text.is_empty() {
            // Shape a space so empty blocks have a caret position and height.
            let text = " ".to_string();
            let run = run_for(&text, &Marks::default(), &[], style, &metrics, &style.theme);
            (text, vec![run])
        } else {
            let local_decos: Vec<(Range<usize>, &DecorationKind)> = decorations
                .iter()
                .filter(|d| d.range.end > block.range.start && d.range.start < block.range.end)
                .map(|d| {
                    let s = d.range.start.max(block.range.start) - block.range.start;
                    let e = d.range.end.min(block.range.end) - block.range.start;
                    (s..e, &d.kind)
                })
                .collect();
            let mut runs = build_runs(block, &local_decos, style, &metrics);
            style_tag_runs(&mut runs, &tag_ranges, &style.theme);
            let mut shown = tag_display(&block.text, &tag_ranges);
            if block.kind.is_upper() {
                // ASCII only, so every byte offset stays put.
                shown.make_ascii_uppercase();
            }
            (shown, runs)
        };

        let display = display.replace(LINE_BREAK, "\n");
        let shaped_lines = window
            .text_system()
            .shape_text(
                SharedString::from(display),
                metrics.font_size,
                &runs,
                Some(wrap_width),
                None,
            )
            .ok()
            .unwrap_or_default();

        let mut segments = Vec::new();
        let mut line_starts = Vec::new();
        let mut visual_start = 0usize;
        let mut offset = 0usize;
        for line in shaped_lines {
            let end = offset + line.text.len();
            for start in wrap_starts(&line) {
                line_starts.push(offset + start);
            }
            visual_start += line.wrap_boundaries().len() + 1;
            segments.push(TextSegment {
                start: offset,
                end,
                visual_start: visual_start - (line.wrap_boundaries().len() + 1),
                line,
            });
            offset = end + 1;
        }
        if segments.is_empty() {
            segments.push(TextSegment {
                start: 0,
                end: 0,
                visual_start: 0,
                line: Default::default(),
            });
            visual_start = 1;
        }
        line_starts.sort_unstable();
        line_starts.dedup();
        let caption_height = metrics.line_height * visual_start.max(1) as f32;
        let text_len = if matches!(block.kind, BlockKind::SceneBreak | BlockKind::Rule) {
            0
        } else {
            block.text.len()
        };
        // Diagrams reserve a stable area for the picture, then the caption
        // line sits below it.
        let (height, image_height, origin_y) = if block.kind == BlockKind::Diagram {
            let image_height = block
                .image
                .as_ref()
                .and_then(|path| image_sizes.get(path))
                .map(|(w, h)| {
                    let ratio = if *w > 0.0 { h / w } else { 0.62 };
                    (wrap_width * ratio).clamp(px(80.), px(560.))
                })
                .unwrap_or_else(|| (wrap_width * 0.62).clamp(px(160.), px(560.)));
            let gap = px(8.);
            (
                image_height + gap + caption_height,
                Some(image_height),
                y + image_height + gap,
            )
        } else {
            (caption_height, None, y)
        };

        let marker = marker_text(block, ordinal).map(|text| {
            let run = run_for(&text, &Marks::default(), &[], style, &metrics, &style.theme);
            let run = TextRun {
                color: style.theme.muted,
                ..run
            };
            let line =
                window
                    .text_system()
                    .shape_line(text.into(), metrics.font_size, &[run], None);
            let x = (text_left - line.width() - px(10.)).max(column_left);
            (line, point(x, y))
        });

        let origin = point(text_left, origin_y);
        let layout = BlockLayout {
            range: block.range.clone(),
            kind: block.kind,
            top: y,
            origin,
            metrics,
            segments,
            line_starts,
            height,
            marker,
            text_len,
            image: block.image.clone(),
            image_height,
            table: None,
            tags: tag_ranges,
            column_left,
            column_width,
        };
        y += height + metrics.space_after;
        out.push(layout);
    }
    out
}

pub(crate) fn column_geometry(style: &EditorStyle, width: Pixels) -> (Pixels, Pixels) {
    let column_width = px(style.max_width)
        .min(width - px(style.padding_x * 2.))
        .max(px(120.));
    let column_left = ((width - column_width) / 2.).max(px(style.padding_x));
    (column_left, column_width)
}

/// Column counts shared by each run of consecutive table rows.
fn table_run_columns(blocks: &[Block]) -> Vec<usize> {
    let mut columns = vec![1usize; blocks.len()];
    let mut ix = 0;
    while ix < blocks.len() {
        if blocks[ix].kind != BlockKind::Table {
            ix += 1;
            continue;
        }
        let mut end = ix;
        let mut count = 1;
        while end < blocks.len() && blocks[end].kind == BlockKind::Table {
            count = count.max(table_cell_ranges(&blocks[end].text).len());
            end += 1;
        }
        for slot in &mut columns[ix..end] {
            *slot = count;
        }
        ix = end;
    }
    columns
}

fn wrap_starts(shaped: &gpui::WrappedLine) -> Vec<usize> {
    let mut starts = vec![0];
    for boundary in shaped.wrap_boundaries() {
        let ix = shaped
            .unwrapped_layout
            .runs
            .get(boundary.run_ix)
            .and_then(|run| run.glyphs.get(boundary.glyph_ix))
            .map(|g| g.index)
            .unwrap_or(0);
        starts.push(ix);
    }
    starts.sort_unstable();
    starts.dedup();
    starts
}

fn spans_within(block: &Block, range: &Range<usize>) -> Vec<Span> {
    let mut spans = Vec::new();
    for span in &block.spans {
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        if start < end {
            spans.push(Span {
                range: start - range.start..end - range.start,
                marks: span.marks.clone(),
            });
        }
    }
    spans
}

/// Selection rectangles inside a table row.
fn table_selection_rects(
    block: &BlockLayout,
    table: &TableRowLayout,
    start: usize,
    end: usize,
) -> Vec<Bounds<Pixels>> {
    let mut rects = Vec::new();
    let lh = block.metrics.line_height;
    for cell in &table.cells {
        if cell.range.is_empty() {
            continue;
        }
        let cs = start.max(cell.range.start);
        let ce = end.min(cell.range.end);
        let whole = start <= cell.range.start && end >= cell.range.end;
        if cs > ce || (!whole && cs == ce) {
            continue;
        }
        let s = cs - cell.range.start;
        let e = ce - cell.range.start;
        for (line_ix, line_start) in cell.line_starts.iter().enumerate() {
            let line_end = cell
                .line_starts
                .get(line_ix + 1)
                .copied()
                .unwrap_or(cell.range.len());
            if line_end < s || *line_start > e {
                continue;
            }
            let seg_start = s.max(*line_start);
            let seg_end = e.min(line_end);
            let x1 = cell
                .line
                .position_for_index(seg_start, lh)
                .map(|p| p.x)
                .unwrap_or(px(0.));
            let x2 = if whole {
                cell.width
            } else {
                cell.line
                    .position_for_index(seg_end, lh)
                    .map(|p| p.x)
                    .unwrap_or(cell.width)
            };
            if x2 <= x1 && !whole {
                continue;
            }
            let y = block.origin.y + lh * line_ix as f32;
            rects.push(Bounds::new(
                point(block.origin.x + cell.x + x1, y),
                size((x2 - x1).max(px(4.)), lh),
            ));
        }
    }
    rects
}

fn marker_text(block: &Block, ordinal: usize) -> Option<String> {
    match block.kind {
        BlockKind::Bullet => Some(if block.indent % 2 == 0 { "•" } else { "◦" }.to_string()),
        BlockKind::Ordered => Some(format!("{ordinal}.")),
        BlockKind::Task => Some("☐".to_string()),
        BlockKind::TaskDone => Some("☑".to_string()),
        _ => None,
    }
}

fn build_runs(
    block: &Block,
    decos: &[(Range<usize>, &DecorationKind)],
    style: &EditorStyle,
    metrics: &BlockMetrics,
) -> Vec<TextRun> {
    build_runs_for(&block.text, &block.spans, decos, style, metrics)
}

/// Shows recognised tags as `(sigh)` instead of `[sigh]`. The document keeps
/// the brackets; both are one byte, so every offset stays the same.
pub(crate) fn tag_display(text: &str, tags: &[(Range<usize>, &'static str)]) -> String {
    if tags.is_empty() {
        return text.to_string();
    }
    let mut bytes = text.as_bytes().to_vec();
    for (range, _) in tags {
        if range.end > range.start && range.end <= bytes.len() {
            if bytes[range.start] == b'[' {
                bytes[range.start] = b'(';
            }
            if bytes[range.end - 1] == b']' {
                bytes[range.end - 1] = b')';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

/// Tags read as stage directions: italic and dimmed, inside their pill.
fn style_tag_runs(
    runs: &mut Vec<TextRun>,
    tags: &[(Range<usize>, &'static str)],
    theme: &EditorTheme,
) {
    if tags.is_empty() {
        return;
    }
    // Split runs at tag edges, then restyle the runs inside a tag.
    let mut edges: Vec<usize> = tags.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut split = Vec::with_capacity(runs.len() + edges.len());
    let mut start = 0usize;
    for run in runs.drain(..) {
        let end = start + run.len;
        let mut cursor = start;
        for edge in edges.iter().copied().filter(|e| *e > start && *e < end) {
            split.push(TextRun {
                len: edge - cursor,
                ..run.clone()
            });
            cursor = edge;
        }
        split.push(TextRun {
            len: end - cursor,
            ..run
        });
        start = end;
    }
    let mut offset = 0usize;
    for run in &mut split {
        let inside = tags
            .iter()
            .any(|(range, _)| range.start <= offset && offset < range.end);
        if inside {
            run.font.style = FontStyle::Italic;
            run.color = theme.muted;
        }
        offset += run.len;
    }
    *runs = split;
}

fn build_runs_for(
    text: &str,
    spans: &[Span],
    decos: &[(Range<usize>, &DecorationKind)],
    style: &EditorStyle,
    metrics: &BlockMetrics,
) -> Vec<TextRun> {
    let len = text.len();
    let mut edges: Vec<usize> = vec![0, len];
    for span in spans {
        edges.push(span.range.start);
        edges.push(span.range.end);
    }
    for (range, _) in decos {
        edges.push(range.start.min(len));
        edges.push(range.end.min(len));
    }
    edges.retain(|e| text.is_char_boundary(*e));
    edges.sort_unstable();
    edges.dedup();

    let mut runs = Vec::with_capacity(edges.len());
    for pair in edges.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a == b {
            continue;
        }
        let marks = spans
            .iter()
            .find(|s| s.range.start <= a && a < s.range.end)
            .map(|s| s.marks.clone())
            .unwrap_or_default();
        let active: Vec<&DecorationKind> = decos
            .iter()
            .filter(|(r, _)| r.start <= a && a < r.end)
            .map(|(_, k)| *k)
            .collect();
        let mut run = run_for(&text[a..b], &marks, &active, style, metrics, &style.theme);
        run.len = b - a;
        runs.push(run);
    }
    runs
}

fn run_for(
    text: &str,
    marks: &Marks,
    decos: &[&DecorationKind],
    style: &EditorStyle,
    metrics: &BlockMetrics,
    theme: &EditorTheme,
) -> TextRun {
    let mut f: Font = font(if metrics.screenplay && !marks.code {
        style.screenplay_font.clone()
    } else if marks.code || metrics.mono {
        style.mono_font.clone()
    } else {
        style.body_font.clone()
    });
    f.weight = if marks.bold {
        FontWeight::BOLD
    } else {
        metrics.weight
    };
    // Emphasis inside an italic block (quotes, epigraphs) reads as roman.
    let italic = marks.italic != (metrics.style == FontStyle::Italic);
    f.style = if italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    if marks.superscript || marks.subscript {
        // Georgia and many body faces lack the `sups`/`subs` features; a
        // script font known to carry them keeps the run visibly changed.
        f.family = style.script_font.clone();
    }
    if marks.superscript {
        f.features = FontFeatures(std::sync::Arc::new(vec![("sups".into(), 1)]));
    } else if marks.subscript {
        f.features = FontFeatures(std::sync::Arc::new(vec![("subs".into(), 1)]));
    } else if marks.small_caps {
        f.features = FontFeatures(std::sync::Arc::new(vec![("smcp".into(), 1)]));
    }

    let color = if marks.link.is_some() {
        theme.link
    } else if metrics.muted {
        theme.muted
    } else {
        theme.text
    };
    let mut underline = (marks.underline || marks.link.is_some()).then_some(UnderlineStyle {
        thickness: px(1.),
        color: Some(color),
        wavy: false,
    });
    let mut background = marks.code.then_some(theme.code_background);
    for deco in decos {
        match deco {
            DecorationKind::Misspelling => {
                underline = Some(UnderlineStyle {
                    thickness: px(1.5),
                    color: Some(theme.misspelling),
                    wavy: true,
                })
            }
            DecorationKind::Marked => {
                underline = Some(UnderlineStyle {
                    thickness: px(2.),
                    color: Some(theme.marked_text),
                    wavy: false,
                })
            }
            DecorationKind::Highlight(color) => background = Some(*color),
        }
    }
    let strikethrough = (marks.strike || metrics.muted).then_some(StrikethroughStyle {
        thickness: px(1.),
        color: Some(color),
    });
    TextRun {
        len: text.len(),
        font: f,
        color,
        background_color: background,
        underline,
        strikethrough,
    }
}

// ---------------------------------------------------------------- element

/// The element that draws a [`ChapterEditor`].
pub struct DocumentElement {
    pub(crate) editor: Entity<ChapterEditor>,
}

pub struct PrepaintState {
    layout: Rc<DocLayout>,
    selection: Vec<Bounds<Pixels>>,
    caret: Option<Bounds<Pixels>>,
    /// Loaded picture for each block, aligned with `layout.blocks`.
    images: Vec<Option<Arc<RenderImage>>>,
    /// Block index of the selected image, if any.
    selected_image: Option<usize>,
}

impl gpui::Element for DocumentElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let editor = self.editor.clone();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => w,
                _ => px(900.),
            });
            let layout = editor.update(cx, |editor, cx| editor.ensure_layout(width, window, cx));
            Size {
                width,
                height: layout.height,
            }
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let layout = self.editor.update(cx, |editor, cx| {
            editor.ensure_layout(bounds.size.width, window, cx)
        });
        let (selection, caret, autoscroll, selected_image) = {
            let editor = self.editor.read(cx);
            let range = editor.selected_range();
            let selection = layout
                .selection_rects(&range)
                .into_iter()
                .map(|r| Bounds::new(r.origin + bounds.origin, r.size))
                .collect::<Vec<_>>();
            let caret = layout
                .point_for_offset(editor.cursor_offset())
                .map(|(p, lh)| Bounds::new(bounds.origin + p, size(px(2.), lh)));
            (
                selection,
                caret,
                editor.wants_autoscroll(),
                editor.selected_image,
            )
        };
        if autoscroll {
            if let Some(caret) = caret {
                self.editor.update(cx, |editor, _| {
                    if editor.scroll_caret_into_view(caret) {
                        // Scrolling is applied on the next frame; ask for one.
                        window.on_next_frame(|window, _| window.refresh());
                    }
                });
            }
        }
        self.editor
            .update(cx, |editor, _| editor.set_bounds(bounds));

        let mut images = Vec::with_capacity(layout.blocks.len());
        for block in &layout.blocks {
            let image = if block.kind == BlockKind::Diagram {
                block.image.as_ref().and_then(|path| {
                    let path = self.editor.read(cx).image_path(path);
                    let resource = Resource::from(path);
                    match window.use_asset::<ImageAssetLoader>(&resource, cx) {
                        Some(Ok(image)) => Some(image),
                        _ => None,
                    }
                })
            } else {
                None
            };
            images.push(image);
        }

        PrepaintState {
            layout,
            selection,
            caret,
            images,
            selected_image,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, theme, blink_on, blink_active) = {
            let editor = self.editor.read(cx);
            (
                editor.focus_handle_ref().clone(),
                editor.style().theme.clone(),
                editor.blink_on,
                editor.blink_active,
            )
        };
        let focused = focus_handle.is_focused(window);
        if !focused {
            if blink_active {
                self.editor
                    .update(cx, |editor, cx| editor.stop_blinking(cx));
            }
        } else if !blink_active {
            // Focus can return through the tab bar or a keyboard shortcut
            // rather than a click, so restart blinking wherever we notice it.
            self.editor
                .update(cx, |editor, cx| editor.start_blinking(cx));
        }
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );

        let layout = prepaint.layout.clone();
        let visible = window.content_mask().bounds;

        for rect in prepaint.selection.drain(..) {
            window.paint_quad(fill(rect, theme.selection));
        }

        for (ix, block) in layout.blocks.iter().enumerate() {
            let top = bounds.origin.y + block.top;
            let bottom = top + block.height;
            if bottom < visible.top() - px(200.) || top > visible.bottom() + px(200.) {
                continue;
            }
            let origin = bounds.origin + block.origin;
            if let Some(table) = &block.table {
                let table_left = bounds.origin.x + layout.column_left;
                let row_top = bounds.origin.y + block.top;
                let row_rect = Bounds::new(
                    point(table_left, row_top),
                    size(layout.column_width, block.height),
                );
                if table.header {
                    window.paint_quad(fill(row_rect, theme.code_background));
                }
                let hairline = px(1.);
                window.paint_quad(fill(
                    Bounds::new(
                        point(table_left, row_top),
                        size(layout.column_width, hairline),
                    ),
                    theme.quote_bar,
                ));
                window.paint_quad(fill(
                    Bounds::new(
                        point(table_left, row_top + block.height - hairline),
                        size(layout.column_width, hairline),
                    ),
                    theme.quote_bar,
                ));
                window.paint_quad(fill(
                    Bounds::new(point(table_left, row_top), size(hairline, block.height)),
                    theme.quote_bar,
                ));
                window.paint_quad(fill(
                    Bounds::new(
                        point(table_left + layout.column_width - hairline, row_top),
                        size(hairline, block.height),
                    ),
                    theme.quote_bar,
                ));
                let columns = table.cells.len().max(1);
                let column_width = layout.column_width / columns as f32;
                for column in 1..columns {
                    let x = table_left + column_width * column as f32;
                    window.paint_quad(fill(
                        Bounds::new(point(x, row_top), size(hairline, block.height)),
                        theme.quote_bar,
                    ));
                }
                for (tag_range, _) in &block.tags {
                    let range =
                        (block.range.start + tag_range.start)..(block.range.start + tag_range.end);
                    for rect in layout.text_rects(&range) {
                        let pill = Bounds::new(
                            point(
                                bounds.origin.x + rect.origin.x - px(2.),
                                bounds.origin.y + rect.origin.y - px(1.),
                            ),
                            size(rect.size.width + px(4.), rect.size.height + px(2.)),
                        );
                        window.paint_quad(fill(pill, theme.tag_background).corner_radii(px(4.)));
                    }
                }
                for cell in &table.cells {
                    let cell_origin = point(origin.x + cell.x, origin.y);
                    let clip = Bounds::new(
                        point(origin.x + cell.x, row_top),
                        size(cell.width, block.height),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                        let _ = cell.line.paint(
                            cell_origin,
                            block.metrics.line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    });
                }
                continue;
            }
            match block.kind {
                BlockKind::Rule => {
                    let y = origin.y + block.metrics.line_height / 2.;
                    let line = Bounds::new(
                        point(bounds.origin.x + layout.column_left, y),
                        size(layout.column_width, px(1.)),
                    );
                    window.paint_quad(fill(line, theme.quote_bar));
                }
                BlockKind::Table => {
                    let rect = Bounds::new(
                        point(origin.x - px(6.), origin.y),
                        size(layout.column_width, block.height),
                    );
                    window.paint_quad(fill(rect, theme.code_background));
                }
                BlockKind::Diagram => {
                    if let Some(image_height) = block.image_height {
                        let width = (layout.column_width - block.metrics.inset).max(px(60.));
                        let rect = Bounds::new(
                            point(origin.x, bounds.origin.y + block.top),
                            size(width, image_height),
                        );
                        let loaded = if let Some(Some(image)) = prepaint.images.get(ix)
                            && image.frame_count() > 0
                        {
                            let image_bounds = ObjectFit::Contain.get_bounds(rect, image.size(0));
                            let _ = window.paint_image(
                                rect,
                                image_bounds,
                                Default::default(),
                                image.clone(),
                                0,
                                false,
                            );
                            true
                        } else {
                            false
                        };
                        if !loaded {
                            window.paint_quad(fill(rect, theme.code_background));
                            window.paint_quad(outline(rect, theme.quote_bar, BorderStyle::Solid));
                        }
                        if prepaint.selected_image == Some(ix) {
                            window.paint_quad(outline(rect, theme.accent, BorderStyle::Solid));
                        }
                    }
                }
                _ => {}
            }
            if matches!(block.kind, BlockKind::Quote | BlockKind::Epigraph) {
                let bar = Bounds::new(
                    point(origin.x - px(16.), origin.y + px(4.)),
                    size(px(3.), block.height - px(8.)),
                );
                window.paint_quad(fill(bar, theme.quote_bar));
            }
            for (tag_range, _) in &block.tags {
                let range =
                    (block.range.start + tag_range.start)..(block.range.start + tag_range.end);
                for rect in layout.text_rects(&range) {
                    let pill = Bounds::new(
                        point(
                            bounds.origin.x + rect.origin.x - px(2.),
                            bounds.origin.y + rect.origin.y - px(1.),
                        ),
                        size(rect.size.width + px(4.), rect.size.height + px(2.)),
                    );
                    window.paint_quad(fill(pill, theme.tag_background).corner_radii(px(4.)));
                }
            }
            for segment in &block.segments {
                let line_height = block.metrics.line_height;
                let segment_origin = point(
                    origin.x,
                    origin.y + line_height * segment.visual_start as f32,
                );
                let (align, align_bounds) = if block.metrics.centered {
                    (
                        TextAlign::Center,
                        Some(Bounds::new(
                            point(bounds.origin.x + layout.column_left, segment_origin.y),
                            size(layout.column_width, line_height),
                        )),
                    )
                } else {
                    (TextAlign::Left, None)
                };
                let paint_origin = align_bounds.map(|b| b.origin).unwrap_or(segment_origin);
                let _ = segment.line.paint_background(
                    paint_origin,
                    line_height,
                    align,
                    align_bounds,
                    window,
                    cx,
                );
                let _ =
                    segment
                        .line
                        .paint(paint_origin, line_height, align, align_bounds, window, cx);
            }
            if let Some((marker, at)) = &block.marker {
                let _ = marker.paint(
                    bounds.origin + *at,
                    block.metrics.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }

        if focused
            && blink_on
            && let Some(caret) = prepaint.caret
        {
            window.paint_quad(fill(caret, theme.caret));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: Pixels) -> TableCellLayout {
        TableCellLayout {
            range: 0..0,
            x,
            width: px(80.),
            line: Default::default(),
            line_starts: vec![0],
        }
    }

    #[test]
    fn tags_display_with_parentheses() {
        let text = "Hi [sigh] there [4]";
        let tags: Vec<(Range<usize>, &'static str)> = nugget_doc::tags::occurrences(text)
            .into_iter()
            .map(|o| (o.range, o.tag.name))
            .collect();
        let shown = tag_display(text, &tags);
        assert_eq!(shown, "Hi (sigh) there [4]");
        assert_eq!(shown.len(), text.len());
    }

    #[test]
    fn table_columns_use_exact_half_open_boundaries() {
        let row = TableRowLayout {
            cells: vec![cell(px(10.)), cell(px(110.)), cell(px(210.))],
            header: true,
            column_width: px(100.),
        };
        assert_eq!(row.cell_at_x(px(0.)).map(|c| c.x), Some(px(10.)));
        assert_eq!(row.cell_at_x(px(99.)).map(|c| c.x), Some(px(10.)));
        // A point exactly on the boundary belongs to the next column only.
        assert_eq!(row.cell_at_x(px(100.)).map(|c| c.x), Some(px(110.)));
        assert_eq!(row.cell_at_x(px(199.)).map(|c| c.x), Some(px(110.)));
        assert_eq!(row.cell_at_x(px(200.)).map(|c| c.x), Some(px(210.)));
        assert_eq!(row.cell_at_x(px(9999.)).map(|c| c.x), Some(px(210.)));
    }
}
