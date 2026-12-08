//! Front and back matter: the pages before and after the main text.
//!
//! Written pages (dedication, preface, acknowledgements…) are ordinary nodes
//! of kind `Front` or `Back`, tagged with their [`MatterPage`] in the node's
//! fields so export can lay them out (a dedication has no heading). Generated
//! pages (title page, copyright, contents…) have no text of their own; they
//! are switched on or off in [`GeneratedPages`] and built on every export.

use serde::{Deserialize, Serialize};

use crate::project::{Node, NodeKind};

/// Field key on a node holding its matter page id.
pub const MATTER_FIELD: &str = "matter";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatterPage {
    // Front, in conventional order.
    Dedication,
    Epigraph,
    Foreword,
    Preface,
    AuthorsNote,
    Introduction,
    Prologue,
    // Back, in conventional order.
    Epilogue,
    Afterword,
    Conclusion,
    Appendix,
    Glossary,
    NotesOnPoems,
    Acknowledgements,
    AboutAuthor,
    ReadingGuide,
}

impl MatterPage {
    pub const FRONT: [MatterPage; 7] = [
        MatterPage::Dedication,
        MatterPage::Epigraph,
        MatterPage::Foreword,
        MatterPage::Preface,
        MatterPage::AuthorsNote,
        MatterPage::Introduction,
        MatterPage::Prologue,
    ];

    pub const BACK: [MatterPage; 9] = [
        MatterPage::Epilogue,
        MatterPage::Afterword,
        MatterPage::Conclusion,
        MatterPage::Appendix,
        MatterPage::Glossary,
        MatterPage::NotesOnPoems,
        MatterPage::Acknowledgements,
        MatterPage::AboutAuthor,
        MatterPage::ReadingGuide,
    ];

    pub fn id(self) -> &'static str {
        match self {
            MatterPage::Dedication => "dedication",
            MatterPage::Epigraph => "epigraph",
            MatterPage::Foreword => "foreword",
            MatterPage::Preface => "preface",
            MatterPage::AuthorsNote => "authors_note",
            MatterPage::Introduction => "introduction",
            MatterPage::Prologue => "prologue",
            MatterPage::Epilogue => "epilogue",
            MatterPage::Afterword => "afterword",
            MatterPage::Conclusion => "conclusion",
            MatterPage::Appendix => "appendix",
            MatterPage::Glossary => "glossary",
            MatterPage::NotesOnPoems => "notes_on_poems",
            MatterPage::Acknowledgements => "acknowledgements",
            MatterPage::AboutAuthor => "about_author",
            MatterPage::ReadingGuide => "reading_guide",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::FRONT
            .iter()
            .chain(Self::BACK.iter())
            .copied()
            .find(|page| page.id() == id)
    }

    /// The page's title, and the node's starting title.
    pub fn title(self, template: &str) -> &'static str {
        match self {
            MatterPage::Dedication => "Dedication",
            MatterPage::Epigraph => "Epigraph",
            MatterPage::Foreword => "Foreword",
            MatterPage::Preface => "Preface",
            MatterPage::AuthorsNote => "Author's note",
            MatterPage::Introduction => "Introduction",
            MatterPage::Prologue => "Prologue",
            MatterPage::Epilogue => "Epilogue",
            MatterPage::Afterword => "Afterword",
            MatterPage::Conclusion => "Conclusion",
            MatterPage::Appendix => "Appendix",
            MatterPage::Glossary => "Glossary",
            MatterPage::NotesOnPoems => "Notes on the poems",
            MatterPage::Acknowledgements => "Acknowledgements",
            MatterPage::AboutAuthor if template == "poem" => "About the poet",
            MatterPage::AboutAuthor => "About the author",
            MatterPage::ReadingGuide => "Reading group guide",
        }
    }

    /// A short hint for the checklist.
    pub fn hint(self) -> &'static str {
        match self {
            MatterPage::Dedication => "A line for someone",
            MatterPage::Epigraph => "A quotation that sets the tone",
            MatterPage::Foreword => "Written by someone else",
            MatterPage::Preface => "Why and how you wrote it",
            MatterPage::AuthorsNote => "A word before the story",
            MatterPage::Introduction => "Opens the subject",
            MatterPage::Prologue => "A scene before Chapter 1",
            MatterPage::Epilogue => "A scene after the end",
            MatterPage::Afterword => "Reflections after the text",
            MatterPage::Conclusion => "Brings the argument home",
            MatterPage::Appendix => "Supporting material",
            MatterPage::Glossary => "Terms and definitions",
            MatterPage::NotesOnPoems => "Sources and context",
            MatterPage::Acknowledgements => "Thanks; for poems, where they first appeared",
            MatterPage::AboutAuthor => "A short bio",
            MatterPage::ReadingGuide => "Questions for book clubs",
        }
    }

    pub fn is_front(self) -> bool {
        Self::FRONT.contains(&self)
    }

    /// Set apart on its own page with no heading (dedication, epigraph).
    pub fn is_untitled(self) -> bool {
        matches!(self, MatterPage::Dedication | MatterPage::Epigraph)
    }

    /// A new node for this page.
    pub fn node(self, template: &str) -> Node {
        let kind = if self.is_front() {
            NodeKind::Front
        } else {
            NodeKind::Back
        };
        let mut node = Node::new(kind, self.title(template));
        node.fields
            .insert(MATTER_FIELD.to_string(), self.id().to_string());
        node
    }

    /// The matter page a node was created as, if any.
    pub fn of(node: &Node) -> Option<Self> {
        node.fields.get(MATTER_FIELD).and_then(|id| Self::parse(id))
    }
}

/// Pages Nugget builds on export. Defaults match books made before this
/// setting existed (title page and contents).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedPages {
    #[serde(default)]
    pub half_title: bool,
    #[serde(default = "yes")]
    pub title_page: bool,
    #[serde(default)]
    pub copyright: bool,
    #[serde(default = "yes")]
    pub contents: bool,
    /// Poems: an index of first lines at the back.
    #[serde(default)]
    pub first_lines_index: bool,
}

fn yes() -> bool {
    true
}

impl Default for GeneratedPages {
    fn default() -> Self {
        Self {
            half_title: false,
            title_page: true,
            copyright: false,
            contents: true,
            first_lines_index: false,
        }
    }
}

/// One generated page, for checklists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedPage {
    HalfTitle,
    TitlePage,
    Copyright,
    Contents,
    FirstLinesIndex,
}

impl GeneratedPage {
    pub const FRONT: [GeneratedPage; 4] = [
        GeneratedPage::HalfTitle,
        GeneratedPage::TitlePage,
        GeneratedPage::Copyright,
        GeneratedPage::Contents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GeneratedPage::HalfTitle => "Half title",
            GeneratedPage::TitlePage => "Title page",
            GeneratedPage::Copyright => "Copyright",
            GeneratedPage::Contents => "Contents",
            GeneratedPage::FirstLinesIndex => "Index of first lines",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            GeneratedPage::HalfTitle => "The title alone, before the title page",
            GeneratedPage::TitlePage => "Title, subtitle and author",
            GeneratedPage::Copyright => "From Book details › Publishing",
            GeneratedPage::Contents => "Rebuilt on every export",
            GeneratedPage::FirstLinesIndex => "Every poem by its first line",
        }
    }
}

impl GeneratedPages {
    pub fn get(&self, page: GeneratedPage) -> bool {
        match page {
            GeneratedPage::HalfTitle => self.half_title,
            GeneratedPage::TitlePage => self.title_page,
            GeneratedPage::Copyright => self.copyright,
            GeneratedPage::Contents => self.contents,
            GeneratedPage::FirstLinesIndex => self.first_lines_index,
        }
    }

    pub fn set(&mut self, page: GeneratedPage, on: bool) {
        match page {
            GeneratedPage::HalfTitle => self.half_title = on,
            GeneratedPage::TitlePage => self.title_page = on,
            GeneratedPage::Copyright => self.copyright = on,
            GeneratedPage::Contents => self.contents = on,
            GeneratedPage::FirstLinesIndex => self.first_lines_index = on,
        }
    }

    pub fn from_list(pages: &[GeneratedPage]) -> Self {
        let mut out = Self {
            half_title: false,
            title_page: false,
            copyright: false,
            contents: false,
            first_lines_index: false,
        };
        for page in pages {
            out.set(*page, true);
        }
        out
    }
}

/// A template's starting choices.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatterDefaults {
    #[serde(default)]
    pub front: Vec<MatterPage>,
    #[serde(default)]
    pub back: Vec<MatterPage>,
    #[serde(default)]
    pub generated: Vec<GeneratedPage>,
}

/// What the author ticked on the New book screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatterChoice {
    pub pages: Vec<MatterPage>,
    pub generated: GeneratedPages,
}

impl MatterChoice {
    pub fn from_defaults(defaults: &MatterDefaults) -> Self {
        let mut pages = defaults.front.clone();
        pages.extend(defaults.back.iter().copied());
        Self {
            pages,
            generated: GeneratedPages::from_list(&defaults.generated),
        }
    }

    pub fn toggle(&mut self, page: MatterPage) {
        if let Some(index) = self.pages.iter().position(|p| *p == page) {
            self.pages.remove(index);
        } else {
            self.pages.push(page);
        }
    }

    pub fn has(&self, page: MatterPage) -> bool {
        self.pages.contains(&page)
    }

    /// Front pages in conventional order.
    pub fn front_nodes(&self, template: &str) -> Vec<Node> {
        MatterPage::FRONT
            .iter()
            .filter(|page| self.has(**page))
            .map(|page| page.node(template))
            .collect()
    }

    /// Back pages in conventional order.
    pub fn back_nodes(&self, template: &str) -> Vec<Node> {
        MatterPage::BACK
            .iter()
            .filter(|page| self.has(**page))
            .map(|page| page.node(template))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matter_nodes_keep_their_page() {
        let node = MatterPage::AboutAuthor.node("poem");
        assert_eq!(node.title, "About the poet");
        assert_eq!(node.kind, NodeKind::Back);
        assert_eq!(MatterPage::of(&node), Some(MatterPage::AboutAuthor));
    }

    #[test]
    fn choices_come_out_in_conventional_order() {
        let mut choice = MatterChoice::default();
        choice.toggle(MatterPage::Introduction);
        choice.toggle(MatterPage::Dedication);
        choice.toggle(MatterPage::AboutAuthor);
        choice.toggle(MatterPage::Acknowledgements);
        let front: Vec<String> = choice
            .front_nodes("fiction")
            .into_iter()
            .map(|n| n.title)
            .collect();
        assert_eq!(front, vec!["Dedication", "Introduction"]);
        let back: Vec<String> = choice
            .back_nodes("fiction")
            .into_iter()
            .map(|n| n.title)
            .collect();
        assert_eq!(back, vec!["Acknowledgements", "About the author"]);
        choice.toggle(MatterPage::Dedication);
        assert!(!choice.has(MatterPage::Dedication));
    }

    #[test]
    fn generated_defaults_match_older_books() {
        let pages: GeneratedPages = toml::from_str("").expect("empty");
        assert!(pages.title_page && pages.contents && !pages.copyright);
        let list = GeneratedPages::from_list(&[GeneratedPage::Copyright]);
        assert!(list.copyright && !list.title_page);
    }
}
