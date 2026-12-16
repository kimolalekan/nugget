use std::path::PathBuf;

use nugget_core::{BookTypography, MatterPage, NodeKind, Project, copyright_lines};
use nugget_doc::tags::{empty_without_tags, rewrite_block};
use nugget_doc::{Block, BlockKind, TagExportMode};

use crate::error::ExportError;
use crate::fonts::FontAsset;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    /// Front matter: introduction, preface.
    Front,
    /// A part / act / collection divider page.
    Divider,
    /// A chapter (or a poem in a collection).
    Chapter,
    /// A section or scene inside a chapter: no new page.
    Subsection,
    Back,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub kind: SectionKind,
    pub title: String,
    pub blocks: Vec<Block>,
    /// The front or back matter page this section was made as.
    pub matter: Option<MatterPage>,
}

impl Section {
    /// A dedication or epigraph: its own page, no heading.
    pub fn is_untitled_matter(&self) -> bool {
        self.matter.is_some_and(MatterPage::is_untitled)
    }
}

/// Title-page details for a screenplay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenplayMeta {
    /// "feature", "short", "tv_hour", "tv_half".
    pub format: String,
    pub draft: String,
    pub based_on: String,
    pub contact: String,
    pub registration: String,
}

impl ScreenplayMeta {
    /// TV scripts print their act breaks.
    pub fn prints_acts(&self) -> bool {
        self.format.starts_with("tv")
    }
}

/// A book ready to typeset.
#[derive(Debug, Clone, Default)]
pub struct Manuscript {
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub language: String,
    pub sections: Vec<Section>,
    /// Project root, so Typst can load diagram images by relative path.
    pub root: Option<PathBuf>,
    /// Generated pages.
    pub half_title: bool,
    pub title_page: bool,
    pub contents: bool,
    pub first_lines_index: bool,
    /// The copyright page's lines; empty for no copyright page.
    pub copyright: Vec<String>,
    /// Set for screenplays, which have their own page layout.
    pub screenplay: Option<ScreenplayMeta>,
    /// Font choices the book carries, when any role was set for it.
    pub typography: Option<BookTypography>,
    /// Font faces carried in the project's `fonts/` folder.
    pub fonts: Vec<FontAsset>,
}

impl Manuscript {
    /// Collects every node of the project in reading order, applying the
    /// project's expression-tag export mode.
    pub fn from_project(project: &Project) -> Result<Self, ExportError> {
        Self::from_project_with_tags(project, project.book.tag_export)
    }

    /// Collects every node of the project in reading order. `tag_mode`
    /// overrides the book's saved choice, which page-count passes use to
    /// ignore tags regardless of how the book is exported.
    pub fn from_project_with_tags(
        project: &Project,
        tag_mode: TagExportMode,
    ) -> Result<Self, ExportError> {
        let mut sections = Vec::new();
        for (_depth, node) in project.outline() {
            let kind = match node.kind {
                NodeKind::Front => SectionKind::Front,
                NodeKind::Back => SectionKind::Back,
                NodeKind::Part | NodeKind::Act | NodeKind::Collection => SectionKind::Divider,
                NodeKind::Chapter | NodeKind::Poem => SectionKind::Chapter,
                NodeKind::Section | NodeKind::Scene => SectionKind::Subsection,
            };
            let mut blocks = Vec::new();
            if crate::file_exists(&project.doc_path(node.id)) {
                for block in project.load_doc(node.id)?.blocks() {
                    // A paragraph or poem line that held only tags stops
                    // being content (or a gap) in a tag-free manuscript.
                    let tag_only = tag_mode == TagExportMode::Remove
                        && empty_without_tags(block.kind, &block.text);
                    let rewritten = rewrite_block(&block, tag_mode);
                    if rewritten.kind == BlockKind::Paragraph && rewritten.text.is_empty() {
                        continue;
                    }
                    if tag_only {
                        continue;
                    }
                    blocks.push(rewritten);
                }
            }
            // Scenes are titled for the author, not the reader.
            let title = if node.kind == NodeKind::Scene {
                String::new()
            } else {
                node.title.clone()
            };
            sections.push(Section {
                kind,
                title,
                blocks,
                matter: MatterPage::of(node),
            });
        }
        let book = &project.book;
        let screenplay = project.template.is_script().then(|| ScreenplayMeta {
            format: if book.format_kind.is_empty() {
                nugget_core::default_format(&project.template.id)
                    .unwrap_or_default()
                    .into()
            } else {
                book.format_kind.clone()
            },
            draft: book.publishing.draft.clone(),
            based_on: book.publishing.based_on.clone(),
            contact: book.publishing.contact.clone(),
            registration: book.publishing.registration.clone(),
        });
        Ok(Self {
            title: book.title.clone(),
            subtitle: book.subtitle.clone(),
            author: book.author.clone(),
            language: book.language.clone(),
            sections,
            root: Some(project.root().to_path_buf()),
            half_title: book.pages.half_title,
            title_page: book.pages.title_page,
            contents: book.pages.contents,
            first_lines_index: book.pages.first_lines_index,
            copyright: if book.pages.copyright && screenplay.is_none() {
                copyright_lines(book)
            } else {
                Vec::new()
            },
            screenplay,
            typography: book.typography.clone(),
            fonts: crate::fonts::load_project_fonts(project.root()),
        })
    }

    pub fn chapter_count(&self) -> usize {
        self.sections
            .iter()
            .filter(|s| s.kind == SectionKind::Chapter)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use nugget_core::{CreateOptions, Project};
    use nugget_doc::Origin;

    use super::*;

    fn tagged_project(name: &str) -> Project {
        let root = std::env::temp_dir().join(format!("nugget-tags-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut project = Project::create(
            root.join("Tagged"),
            CreateOptions {
                title: "Tagged".into(),
                author: String::new(),
                template: "fiction".into(),
                use_parts: false,
                ..Default::default()
            },
        )
        .unwrap();
        let node = project
            .outline()
            .into_iter()
            .find(|(_, node)| !node.kind.is_container() && node.children.is_empty())
            .map(|(_, node)| node.id)
            .unwrap();
        let mut doc = project.load_doc(node).unwrap();
        doc.insert(0, "Hello [laugh] world.\n\n[short pause]\n", Origin::User)
            .unwrap();
        project.save_doc(node, &doc).unwrap();
        project
    }

    #[test]
    fn applies_remove_keep_and_stage_direction_modes() {
        let project = tagged_project("modes");
        let remove = Manuscript::from_project_with_tags(&project, TagExportMode::Remove).unwrap();
        let keep = Manuscript::from_project_with_tags(&project, TagExportMode::Keep).unwrap();
        let stage =
            Manuscript::from_project_with_tags(&project, TagExportMode::StageDirections).unwrap();
        let blocks = |manuscript: &Manuscript| {
            manuscript
                .sections
                .iter()
                .flat_map(|section| section.blocks.iter())
                .map(|block| block.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(blocks(&remove), vec!["Hello  world."]);
        assert_eq!(blocks(&keep), vec!["Hello [laugh] world.", "[short pause]"]);
        assert_eq!(
            blocks(&stage),
            vec!["Hello (laughs) world.", "(a short pause)"]
        );
        let _ = fs::remove_dir_all(project.root());
    }
}
