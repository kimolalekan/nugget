//! The book: a tree of nodes (parts, chapters, scenes, poems...) described
//! in `book.toml`, with each node's text in its own Loro document.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use nugget_doc::{BlockKind, ChapterDoc, Spelling, TagExportMode};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{CoreError, IoContext};
use crate::matter::{GeneratedPages, MatterChoice};
use crate::narration::NarratorVoice;
use crate::publishing::Publishing;
use crate::template::{StarterNode, Template};

const MANIFEST: &str = "book.toml";
const DOCS_DIR: &str = "docs";
const TRASH_DIR: &str = ".trash";
const FORMAT_VERSION: u32 = 2;

/// Folder holding the font files a book carries with it.
pub const FONTS_DIR: &str = "fonts";
/// The font manifest inside [`FONTS_DIR`].
pub const FONT_MANIFEST: &str = "fonts/manifest.json";

/// A book's own font choices, saved when a font is chosen for a role.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookTypography {
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Front,
    Back,
    Part,
    Act,
    Chapter,
    Section,
    Scene,
    Collection,
    Poem,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Front => "front matter",
            NodeKind::Back => "back matter",
            NodeKind::Part => "part",
            NodeKind::Act => "act",
            NodeKind::Chapter => "chapter",
            NodeKind::Section => "section",
            NodeKind::Scene => "scene",
            NodeKind::Collection => "collection",
            NodeKind::Poem => "poem",
        }
    }

    /// Containers group other nodes; their own text is optional.
    pub fn is_container(self) -> bool {
        matches!(self, NodeKind::Part | NodeKind::Act | NodeKind::Collection)
    }

    /// Only content nodes carry a synopsis. Front and back matter pages hold
    /// their own text, and grouping nodes have none.
    pub fn has_synopsis(self) -> bool {
        !self.is_container() && !matches!(self, NodeKind::Front | NodeKind::Back)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Idea,
    Drafting,
    Revising,
    Done,
}

/// One entry in the binder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Node {
    pub id: Ulid,
    pub kind: NodeKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub synopsis: String,
    #[serde(default)]
    pub status: Status,
    /// Cached word count of this node's own text, updated on save.
    #[serde(default)]
    pub words: u32,
    /// Template-specific fields (POV, place, time; poem form...).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(kind: NodeKind, title: impl Into<String>) -> Self {
        Self {
            id: Ulid::generate(),
            kind,
            title: title.into(),
            synopsis: String::new(),
            status: Status::Idea,
            words: 0,
            fields: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    fn from_starter(starter: &StarterNode) -> Self {
        let mut node = Node::new(starter.kind, starter.title.clone());
        node.children = starter.children.iter().map(Node::from_starter).collect();
        node
    }

    /// Words in this node and everything under it.
    pub fn total_words(&self) -> u32 {
        self.words + self.children.iter().map(Node::total_words).sum::<u32>()
    }
}

/// Contents of `book.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Book {
    pub format: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "default_language")]
    pub language: String,
    pub template: String,
    #[serde(default)]
    pub target_words: u32,
    pub created: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub isbn: String,
    /// How expression tags are treated in exported manuscripts.
    #[serde(default)]
    pub tag_export: TagExportMode,
    /// Whether the editor shows page-start markers in its left margin.
    #[serde(default = "default_true")]
    pub show_page_markers: bool,
    /// The spelling convention proofreading follows. Older books default to
    /// the system locale.
    #[serde(default = "default_spelling")]
    pub spelling: Spelling,
    /// Read-aloud speed. Unset means the template default (0.9× for poems).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narration_speed: Option<f32>,
    /// The AI or system voice used to read this book.
    #[serde(default)]
    pub narrator_voice: NarratorVoice,
    /// Pages built on export (title page, copyright, contents…).
    #[serde(default)]
    pub pages: GeneratedPages,
    /// ISBNs beyond the paperback one, imprint, edition, credits; draft
    /// details for screenplays.
    #[serde(default)]
    pub publishing: Publishing,
    /// Screenplay format; empty for books.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format_kind: String,
    /// Font choices the book carries, when any role was set for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typography: Option<BookTypography>,
    #[serde(default)]
    pub nodes: Vec<Node>,
}

fn default_true() -> bool {
    true
}

fn default_spelling() -> Spelling {
    Spelling::from_system()
}

fn default_language() -> String {
    "en".to_string()
}

/// Builds the starter tree, optionally dropping the outer grouping level so the
/// book starts flat (chapters/scenes/poems at the top level).
fn starter_nodes(template: &Template, use_parts: bool) -> Vec<Node> {
    if use_parts {
        return template.starter.iter().map(Node::from_starter).collect();
    }
    let mut nodes = Vec::new();
    for starter in &template.starter {
        if starter.children.is_empty() {
            nodes.push(Node::from_starter(starter));
        } else {
            nodes.extend(starter.children.iter().map(Node::from_starter));
        }
    }
    nodes
}

#[derive(Debug, Clone, Default)]
pub struct CreateOptions {
    pub title: String,
    pub author: String,
    pub template: String,
    /// When false, the template's outer grouping level is skipped and its
    /// children become the top level (a flat manuscript).
    pub use_parts: bool,
    /// Front and back matter ticked on the New book screen. `None` uses the
    /// template's defaults.
    pub matter: Option<MatterChoice>,
    /// Script format: "feature", "short", "tv_hour", "tv_half" for
    /// screenplays; "podcast", "video", "drama" for audio and video.
    pub format: Option<String>,
}

/// An open project on disk.
#[derive(Debug, Clone)]
pub struct Project {
    root: PathBuf,
    pub book: Book,
    pub template: Template,
}

impl Project {
    /// Creates a new project folder at `path` (`.nugget` is appended if missing).
    pub fn create(path: impl AsRef<Path>, options: CreateOptions) -> Result<Self, CoreError> {
        let mut root = path.as_ref().to_path_buf();
        if root.extension().and_then(|e| e.to_str()) != Some("nugget") {
            root.set_extension("nugget");
        }
        let template = Template::by_id(&options.template)?;
        fs::create_dir_all(root.join(DOCS_DIR)).at(&root)?;
        fs::create_dir_all(root.join("notes")).at(&root)?;
        fs::create_dir_all(root.join("exports")).at(&root)?;
        write_atomic(
            &root.join(".gitignore"),
            b"exports/\n.trash/\naudio/*.wav\naudio/*.mp3\naudio/*.m4a\n",
        )?;

        let matter = options
            .matter
            .clone()
            .unwrap_or_else(|| MatterChoice::from_defaults(&template.matter));
        let mut nodes = matter.front_nodes(&template.id);
        if template.is_script() {
            let format = options
                .format
                .as_deref()
                .or_else(|| crate::template::default_format(&template.id))
                .unwrap_or_default();
            nodes.extend(
                crate::template::format_starter(&template.id, format)
                    .iter()
                    .map(Node::from_starter),
            );
        } else {
            nodes.extend(starter_nodes(&template, options.use_parts));
        }
        nodes.extend(matter.back_nodes(&template.id));
        let target_words = options
            .format
            .as_deref()
            .and_then(|format| crate::template::format_target(&template.id, format))
            .unwrap_or(template.default_target_words);
        let book = Book {
            format: FORMAT_VERSION,
            title: options.title,
            subtitle: String::new(),
            author: options.author,
            language: default_language(),
            template: template.id.clone(),
            target_words,
            created: Utc::now(),
            description: String::new(),
            isbn: String::new(),
            tag_export: template.default_tag_export(),
            show_page_markers: true,
            spelling: Spelling::from_system(),
            narration_speed: None,
            narrator_voice: NarratorVoice::default(),
            pages: matter.generated,
            publishing: Publishing::default(),
            format_kind: options.format.clone().unwrap_or_default(),
            typography: None,
            nodes,
        };
        let project = Project {
            root,
            book,
            template,
        };
        project.save()?;
        Ok(project)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let root = path.as_ref().to_path_buf();
        let manifest = root.join(MANIFEST);
        if !manifest.exists() {
            return Err(CoreError::NotAProject(root));
        }
        let text = fs::read_to_string(&manifest).at(&manifest)?;
        let mut book: Book = toml::from_str(&text)?;
        let template = Template::by_id(&book.template)?;
        if book.format < FORMAT_VERSION {
            // Screenplays used to inherit the Remove default. Only replace that
            // old default; a chosen Keep or StageDirections setting is kept.
            if book.tag_export == TagExportMode::Remove {
                book.tag_export = template.default_tag_export();
            }
            book.format = FORMAT_VERSION;
        }
        Ok(Project {
            root,
            book,
            template,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn save(&self) -> Result<(), CoreError> {
        let text = toml::to_string_pretty(&self.book)?;
        write_atomic(&self.root.join(MANIFEST), text.as_bytes())
    }

    // ------------------------------------------------------------- nodes

    pub fn node(&self, id: Ulid) -> Option<&Node> {
        find(&self.book.nodes, id)
    }

    pub fn node_mut(&mut self, id: Ulid) -> Option<&mut Node> {
        find_mut(&mut self.book.nodes, id)
    }

    /// Every node in reading order, with its depth.
    pub fn outline(&self) -> Vec<(usize, &Node)> {
        fn walk<'a>(nodes: &'a [Node], depth: usize, out: &mut Vec<(usize, &'a Node)>) {
            for node in nodes {
                out.push((depth, node));
                walk(&node.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.book.nodes, 0, &mut out);
        out
    }

    /// Nodes that hold text, in reading order.
    pub fn text_nodes(&self) -> Vec<&Node> {
        self.outline()
            .into_iter()
            .filter(|(_, n)| !n.kind.is_container() || self.doc_path(n.id).exists())
            .map(|(_, n)| n)
            .collect()
    }

    pub fn total_words(&self) -> u32 {
        self.book.nodes.iter().map(Node::total_words).sum()
    }

    /// Adds a node under `parent` (or at the top level) at `index` (or the end).
    pub fn add_node(
        &mut self,
        parent: Option<Ulid>,
        index: Option<usize>,
        node: Node,
    ) -> Result<Ulid, CoreError> {
        let id = node.id;
        let siblings = match parent {
            Some(pid) => {
                &mut find_mut(&mut self.book.nodes, pid)
                    .ok_or(CoreError::NodeNotFound(pid))?
                    .children
            }
            None => &mut self.book.nodes,
        };
        let at = index.unwrap_or(siblings.len()).min(siblings.len());
        siblings.insert(at, node);
        self.save()?;
        Ok(id)
    }

    /// The position just past the manuscript, before any back matter.
    pub fn manuscript_end(&self) -> usize {
        self.book
            .nodes
            .iter()
            .position(|node| node.kind == NodeKind::Back)
            .unwrap_or(self.book.nodes.len())
    }

    /// Inserts `node` directly after the sibling `id`, under the same parent.
    pub fn insert_after(&mut self, id: Ulid, node: Node) -> Result<Ulid, CoreError> {
        let (parent, index) =
            locate(&self.book.nodes, id, None).ok_or(CoreError::NodeNotFound(id))?;
        self.add_node(parent, Some(index + 1), node)
    }

    /// Moves a node (with its children) to a new parent and position.
    pub fn move_node(
        &mut self,
        id: Ulid,
        new_parent: Option<Ulid>,
        index: usize,
    ) -> Result<(), CoreError> {
        if new_parent == Some(id)
            || new_parent.is_some_and(|p| {
                self.node(id)
                    .is_some_and(|n| find(&n.children, p).is_some())
            })
        {
            // Can't move a node into itself.
            return Ok(());
        }
        let node = take(&mut self.book.nodes, id).ok_or(CoreError::NodeNotFound(id))?;
        let siblings = match new_parent {
            Some(pid) => {
                &mut find_mut(&mut self.book.nodes, pid)
                    .ok_or(CoreError::NodeNotFound(pid))?
                    .children
            }
            None => &mut self.book.nodes,
        };
        let at = index.min(siblings.len());
        siblings.insert(at, node);
        self.save()
    }

    /// Removes a node and moves its documents to `.trash`, so nothing is lost.
    pub fn remove_node(&mut self, id: Ulid) -> Result<Node, CoreError> {
        let node = take(&mut self.book.nodes, id).ok_or(CoreError::NodeNotFound(id))?;
        let trash = self.root.join(TRASH_DIR);
        fs::create_dir_all(&trash).at(&trash)?;
        let mut stack = vec![&node];
        while let Some(n) = stack.pop() {
            let path = self.doc_path(n.id);
            if path.exists() {
                let dest = trash.join(path.file_name().unwrap_or_default());
                fs::rename(&path, &dest).at(&path)?;
            }
            stack.extend(n.children.iter());
        }
        self.save()?;
        Ok(node)
    }

    // --------------------------------------------------------- documents

    pub fn doc_path(&self, id: Ulid) -> PathBuf {
        self.root.join(DOCS_DIR).join(format!("{id}.loro"))
    }

    /// Loads a node's document, or a new one if it has no text yet.
    pub fn load_doc(&self, id: Ulid) -> Result<ChapterDoc, CoreError> {
        let path = self.doc_path(id);
        if !path.exists() {
            let mut doc = ChapterDoc::new();
            let start = self
                .template
                .default_block
                .as_deref()
                .and_then(BlockKind::parse)
                .filter(|kind| *kind != BlockKind::Paragraph);
            if let Some(kind) = start {
                doc.set_block_kind(0..0, kind, nugget_doc::Origin::Import)?;
            }
            return Ok(doc);
        }
        let bytes = fs::read(&path).at(&path)?;
        Ok(ChapterDoc::from_snapshot(&bytes)?)
    }

    // ------------------------------------------------------------- export

    /// Copies the whole project package to `destination` as a shareable
    /// `.nugget` folder. Generated output (exports, trash) and the internal
    /// git repository are left out; manuscripts, notes and the AI-use log stay.
    pub fn export_package(&self, destination: &Path) -> Result<(), CoreError> {
        if destination.starts_with(&self.root) {
            return Err(CoreError::ExportIntoItself(destination.to_path_buf()));
        }
        if destination.exists() {
            return Err(CoreError::AlreadyExists(destination.to_path_buf()));
        }
        copy_package(&self.root, destination)
    }

    /// Saves a node's document and updates its cached word count.
    pub fn save_doc(&mut self, id: Ulid, doc: &ChapterDoc) -> Result<(), CoreError> {
        let bytes = doc.export_snapshot()?;
        write_atomic(&self.doc_path(id), &bytes)?;
        let words = doc.word_count() as u32;
        if let Some(node) = self.node_mut(id)
            && node.words != words
        {
            node.words = words;
            if node.status == Status::Idea && words > 0 {
                node.status = Status::Drafting;
            }
            self.save()?;
        }
        Ok(())
    }
}

/// Writes a file via a temporary file and rename, so a crash mid-save never
/// leaves a half-written chapter.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).at(dir)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    {
        let mut file = fs::File::create(&tmp).at(&tmp)?;
        file.write_all(bytes).at(&tmp)?;
        file.sync_all().at(&tmp)?;
    }
    fs::rename(&tmp, path).at(path)
}

fn copy_package(src: &Path, dst: &Path) -> Result<(), CoreError> {
    fs::create_dir_all(dst).at(dst)?;
    for entry in fs::read_dir(src).at(src)? {
        let entry = entry.at(src)?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(name.as_ref(), ".git" | "exports" | ".trash" | ".DS_Store")
            || name.ends_with(".tmp")
        {
            continue;
        }
        let kind = entry.file_type().at(&path)?;
        if kind.is_dir() {
            copy_package(&path, &dst.join(name.as_ref()))?;
        } else if kind.is_file() {
            fs::copy(&path, dst.join(name.as_ref())).at(&path)?;
        }
    }
    Ok(())
}

/// The parent and index of `id` among its siblings.
fn locate(nodes: &[Node], id: Ulid, parent: Option<Ulid>) -> Option<(Option<Ulid>, usize)> {
    for (index, node) in nodes.iter().enumerate() {
        if node.id == id {
            return Some((parent, index));
        }
        if let Some(found) = locate(&node.children, id, Some(node.id)) {
            return Some(found);
        }
    }
    None
}

fn find(nodes: &[Node], id: Ulid) -> Option<&Node> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find(&node.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_mut(nodes: &mut [Node], id: Ulid) -> Option<&mut Node> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find_mut(&mut node.children, id) {
            return Some(found);
        }
    }
    None
}

fn take(nodes: &mut Vec<Node>, id: Ulid) -> Option<Node> {
    if let Some(pos) = nodes.iter().position(|n| n.id == id) {
        return Some(nodes.remove(pos));
    }
    nodes.iter_mut().find_map(|n| take(&mut n.children, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nugget_doc::Origin;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nugget-test-{name}-{}", Ulid::generate()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_open_and_save_docs() {
        let dir = temp_dir("create");
        let mut project = Project::create(
            dir.join("Why We Wonder"),
            CreateOptions {
                title: "Why We Wonder".into(),
                author: "A. Writer".into(),
                template: "nonfiction".into(),
                use_parts: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(project.root().ends_with("Why We Wonder.nugget"));
        let chapter = project
            .outline()
            .into_iter()
            .find(|(_, n)| n.kind == NodeKind::Chapter)
            .unwrap()
            .1
            .id;

        let mut doc = project.load_doc(chapter).unwrap();
        doc.insert(0, "Curiosity rarely begins with ignorance.", Origin::User)
            .unwrap();
        project.save_doc(chapter, &doc).unwrap();

        let reopened = Project::open(project.root()).unwrap();
        assert_eq!(reopened.node(chapter).unwrap().words, 5);
        assert_eq!(reopened.node(chapter).unwrap().status, Status::Drafting);
        assert_eq!(reopened.load_doc(chapter).unwrap().text(), doc.text());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn page_markers_default_on_for_older_books() {
        let manifest = r#"
format = 1
title = "Old Book"
author = "A. Writer"
template = "fiction"
created = "2024-01-01T00:00:00Z"
"#;
        let book: Book = toml::from_str(manifest).unwrap();
        assert!(book.show_page_markers);
        assert_eq!(book.tag_export, TagExportMode::Remove);
        assert_eq!(book.spelling, Spelling::from_system());

        let project_dir = temp_dir("markers");
        let mut project = Project::create(
            project_dir.join("Markers"),
            CreateOptions {
                title: "Markers".into(),
                author: String::new(),
                template: "fiction".into(),
                use_parts: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(project.book.show_page_markers);
        project.book.show_page_markers = false;
        project.book.tag_export = TagExportMode::StageDirections;
        project.book.spelling = Spelling::Uk;
        project.save().unwrap();
        let reopened = Project::open(project.root()).unwrap();
        assert!(!reopened.book.show_page_markers);
        assert_eq!(reopened.book.tag_export, TagExportMode::StageDirections);
        assert_eq!(reopened.book.spelling, Spelling::Uk);
        fs::remove_dir_all(project_dir).ok();
    }

    #[test]
    fn old_screenplays_pick_up_the_stage_direction_default() {
        let dir = temp_dir("script-tags");
        let mut project = Project::create(
            dir.join("Script"),
            CreateOptions {
                title: "Script".into(),
                author: String::new(),
                template: "screenplay".into(),
                format: Some("feature".into()),
                ..Default::default()
            },
        )
        .unwrap();
        project.book.format = 1;
        project.book.tag_export = TagExportMode::Remove;
        project.save().unwrap();

        let reopened = Project::open(project.root()).unwrap();
        assert_eq!(reopened.book.format, FORMAT_VERSION);
        assert_eq!(reopened.book.tag_export, TagExportMode::StageDirections);
        fs::remove_dir_all(project.root()).ok();
    }

    #[test]
    fn move_and_remove_nodes() {
        let dir = temp_dir("move");
        let mut project = Project::create(
            dir.join("Novel"),
            CreateOptions {
                title: "Novel".into(),
                author: String::new(),
                template: "fiction".into(),
                use_parts: true,
                // No front or back matter, so the act is the first node.
                matter: Some(MatterChoice::default()),
                ..Default::default()
            },
        )
        .unwrap();
        let act = project.book.nodes[0].id;
        let ch2 = project
            .add_node(Some(act), None, Node::new(NodeKind::Chapter, "Chapter 2"))
            .unwrap();
        project.move_node(ch2, Some(act), 0).unwrap();
        assert_eq!(project.book.nodes[0].children[0].id, ch2);
        // Moving a node into its own child is ignored.
        let scene = project.book.nodes[0].children[1].children[0].id;
        project.move_node(act, Some(scene), 0).unwrap();
        assert_eq!(project.book.nodes[0].id, act);
        project.remove_node(ch2).unwrap();
        assert!(project.node(ch2).is_none());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn only_content_nodes_have_synopses() {
        assert!(NodeKind::Chapter.has_synopsis());
        assert!(NodeKind::Scene.has_synopsis());
        assert!(NodeKind::Section.has_synopsis());
        assert!(NodeKind::Poem.has_synopsis());
        assert!(!NodeKind::Part.has_synopsis());
        assert!(!NodeKind::Act.has_synopsis());
        assert!(!NodeKind::Collection.has_synopsis());
        assert!(!NodeKind::Front.has_synopsis());
        assert!(!NodeKind::Back.has_synopsis());
    }

    #[test]
    fn manuscript_ends_before_back_matter() {
        let dir = temp_dir("manuscript-end");
        let project = Project::create(
            dir.join("Essays"),
            CreateOptions {
                title: "Essays".into(),
                template: "nonfiction".into(),
                use_parts: false,
                ..Default::default()
            },
        )
        .unwrap();
        let end = project.manuscript_end();
        assert!(
            project.book.nodes[..end]
                .iter()
                .all(|node| node.kind != NodeKind::Back)
        );
        assert_eq!(project.book.nodes[end].kind, NodeKind::Back);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn insert_after_lands_next_to_the_sibling() {
        let dir = temp_dir("insert-after");
        let mut project = Project::create(
            dir.join("Novel"),
            CreateOptions {
                title: "Novel".into(),
                author: String::new(),
                template: "fiction".into(),
                use_parts: true,
                // No front or back matter, so the act is the first node.
                matter: Some(MatterChoice::default()),
                ..Default::default()
            },
        )
        .unwrap();
        let act = project.book.nodes[0].id;
        let ch1 = project.book.nodes[0].children[0].id;
        let ch2 = project
            .add_node(Some(act), None, Node::new(NodeKind::Chapter, "Chapter 2"))
            .unwrap();
        let between = project
            .insert_after(ch1, Node::new(NodeKind::Chapter, "Between"))
            .unwrap();
        let ids: Vec<Ulid> = project.book.nodes[0]
            .children
            .iter()
            .map(|node| node.id)
            .collect();
        assert_eq!(ids, vec![ch1, between, ch2]);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn templates_add_their_front_and_back_matter() {
        let dir = temp_dir("matter");
        let project = Project::create(
            dir.join("Essays"),
            CreateOptions {
                title: "Essays".into(),
                template: "nonfiction".into(),
                use_parts: false,
                ..Default::default()
            },
        )
        .unwrap();
        let kinds: Vec<(NodeKind, String)> = project
            .book
            .nodes
            .iter()
            .map(|node| (node.kind, node.title.clone()))
            .collect();
        assert_eq!(
            kinds.first(),
            Some(&(NodeKind::Front, "Introduction".to_string()))
        );
        assert_eq!(
            kinds.last(),
            Some(&(NodeKind::Back, "About the author".to_string()))
        );
        assert!(project.book.pages.copyright);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn screenplays_start_with_their_format() {
        let dir = temp_dir("script");
        let project = Project::create(
            dir.join("Pilot"),
            CreateOptions {
                title: "Pilot".into(),
                template: "screenplay".into(),
                format: Some("tv_half".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(project.book.target_words, 30);
        assert_eq!(project.book.nodes[0].title, "Cold open");
        let scene = project.book.nodes[0].children[0].id;
        assert_eq!(
            project.load_doc(scene).unwrap().blocks()[0].kind,
            BlockKind::SceneHeading
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn poem_template_starts_docs_as_poem_lines() {
        let dir = temp_dir("poem");
        let project = Project::create(
            dir.join("Small Hours"),
            CreateOptions {
                title: "Small Hours".into(),
                author: String::new(),
                template: "poem".into(),
                use_parts: true,
                ..Default::default()
            },
        )
        .unwrap();
        let poem = project
            .outline()
            .into_iter()
            .find(|(_, n)| n.kind == NodeKind::Poem)
            .unwrap()
            .1
            .id;
        assert_eq!(
            project.load_doc(poem).unwrap().blocks()[0].kind,
            BlockKind::Poem
        );
        fs::remove_dir_all(dir).ok();
    }
}
