//! The prompt library. Each action builds a [`ChatRequest`] from the
//! passage and a compact summary of where it sits in the book; the whole
//! manuscript is never sent for inline actions.

use crate::catalog;
use crate::types::ChatRequest;
use nugget_doc::Spelling;

/// What the assistant is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Proofread,
    Tighten,
    Clarify,
    Expand,
    /// Question mode: probing questions, no rewriting.
    AskQuestions,
    /// Flag claims that need a source.
    Cite,
    CheckArgument,
    Dialogue,
    Continuity,
    Pacing,
    /// Poetry reading notes (never rewrites).
    Meter,
    Sound,
    Sequence,
    /// Hooks and a 60-second script for short-form video.
    ShortForm,
    /// Free-form question about the chapter.
    Chat(String),
}

impl Action {
    /// Whether the action returns replacement text for the selection.
    pub fn rewrites(&self) -> bool {
        matches!(
            self,
            Action::Tighten | Action::Clarify | Action::Expand | Action::Dialogue
        )
    }

    pub fn id(&self) -> &'static str {
        match self {
            Action::Proofread => "proofread",
            Action::Tighten => "tighten",
            Action::Clarify => "clarify",
            Action::Expand => "expand",
            Action::AskQuestions => "ask_questions",
            Action::Cite => "cite",
            Action::CheckArgument => "check_argument",
            Action::Dialogue => "dialogue",
            Action::Continuity => "continuity",
            Action::Pacing => "pacing",
            Action::Meter => "meter",
            Action::Sound => "sound",
            Action::Sequence => "sequence",
            Action::ShortForm => "short_form",
            Action::Chat(_) => "chat",
        }
    }
}

/// Where the passage sits, kept small on purpose.
#[derive(Debug, Clone, Default)]
pub struct PromptContext {
    pub book_title: String,
    /// "nonfiction", "fiction" or "poem".
    pub template: String,
    /// One line per chapter/section title, for orientation.
    pub outline: String,
    pub node_title: String,
    pub synopsis: String,
    /// A little text before and after the selection.
    pub before: String,
    pub selection: String,
    pub after: String,
    /// The whole chapter with stable paragraph IDs (`[p1] ...`), used by the
    /// structured assistant requests.
    pub chapter: String,
    /// Codex notes for fiction (characters, places) relevant to the passage.
    pub notes: String,
}

const VOICE: &str = "You are a writing assistant inside Nugget, a tool for authors. \
The author's voice comes first: keep their vocabulary, rhythm and point of view. \
Never invent facts, quotes or citations. If something is uncertain, say so. \
Expression tags in square brackets (for example [laugh] or [short pause]) are \
performance directions. Keep every one exactly as written and in place; never \
add, remove, translate or reorder them.";

pub fn build(action: &Action, ctx: &PromptContext) -> ChatRequest {
    let kind = match ctx.template.as_str() {
        "fiction" => "a novel",
        "poem" => "a poetry collection",
        _ => "a non-fiction book",
    };
    let system = format!(
        "{VOICE}\n\nThe author is writing {kind} titled \"{}\". Book outline:\n{}\n\nCurrent section: \"{}\". Synopsis: {}{}",
        ctx.book_title,
        ctx.outline.trim(),
        ctx.node_title,
        if ctx.synopsis.is_empty() {
            "(none)"
        } else {
            &ctx.synopsis
        },
        if ctx.notes.is_empty() {
            String::new()
        } else {
            format!("\n\nReference notes:\n{}", ctx.notes)
        },
    );
    let passage = format!(
        "Text before (for context only):\n<<<\n{}\n>>>\n\nPassage:\n<<<\n{}\n>>>\n\nText after (for context only):\n<<<\n{}\n>>>",
        ctx.before.trim(),
        ctx.selection,
        ctx.after.trim()
    );
    let rewrite_rule = "Return only the revised passage, with no preamble, quotes or commentary.";
    let task = match action {
        Action::Proofread => "Correct only spelling, grammar, punctuation, typos, repeated words and wrong word forms. Do not rewrite or change style.".to_string(),
        Action::Tighten => format!("Tighten the passage: cut redundancy and filler, keep every idea. {rewrite_rule}"),
        Action::Clarify => format!("Make the passage clearer for a general reader without simplifying the ideas. {rewrite_rule}"),
        Action::Expand => format!("Expand the passage with one concrete example or image that fits the surrounding text, about 30–60% longer. {rewrite_rule}"),
        Action::Dialogue => format!("Polish the dialogue in the passage so each speaker sounds distinct; keep the content of what they say. {rewrite_rule}"),
        Action::AskQuestions => "Do not rewrite anything. Ask the author 3 short, specific questions that would make this passage stronger (a missing example, a claim a sceptic would challenge, an unclear step). Return a numbered list of questions only.".to_string(),
        Action::Cite => "List each factual claim in the passage that a careful reader would expect a source for, quoting the claim briefly and saying what kind of source would support it. Do not invent sources. Return a numbered list; return \"None\" if there are none.".to_string(),
        Action::CheckArgument => "Assess the argument in the passage: name any gap, leap or unsupported step, in at most 4 bullet points. Do not rewrite.".to_string(),
        Action::Continuity => "Check the passage against the reference notes for continuity errors (names, physical details, timeline, places). List each conflict with the note it contradicts. Return \"No conflicts\" if there are none.".to_string(),
        Action::Pacing => "Describe the pacing of the passage in 2–3 sentences: where tension rises and falls, and the share of dialogue. Do not rewrite.".to_string(),
        Action::Meter => "Read the poem's meter and line lengths. Note the dominant pattern and any lines that break it, as possible intentional effects, in at most 4 short points. Do not rewrite or suggest replacement lines.".to_string(),
        Action::Sound => "Describe the sound patterns in the poem (assonance, consonance, internal rhyme) in at most 4 short points. Do not rewrite.".to_string(),
        Action::Sequence => "Given the collection outline, comment in 2–3 sentences on where this poem sits in the sequence and which neighbouring poem it echoes. Do not rewrite.".to_string(),
        Action::ShortForm => "From the passage, write: (1) three one-line hooks for a short video, each a question that sparks curiosity; (2) a 60-second spoken script in the author's voice. Keep facts to what the passage says.".to_string(),
        Action::Chat(question) => format!("Answer the author's question about the passage: {question}"),
    };
    let mut request = ChatRequest::new(system, format!("{passage}\n\n{task}"));
    request.max_tokens = if matches!(action, Action::Proofread) {
        2_000
    } else if action.rewrites() {
        2_000
    } else {
        1_000
    };
    request.temperature = Some(if matches!(action, Action::ShortForm | Action::Expand) {
        0.8
    } else {
        0.4
    });
    request
}

/// Builds the structured, catalog-based request used by the assistant thread
/// and inline rewrites.
pub fn build_structured(action: &Action, ctx: &PromptContext) -> ChatRequest {
    let kind = match ctx.template.as_str() {
        "fiction" => "a novel",
        "poem" => "a poetry collection",
        _ => "a non-fiction book",
    };
    let system = format!(
        "{VOICE}\n\nThe author is writing {kind} titled \"{}\". Book outline:\n{}\n\nCurrent section: \"{}\". Synopsis: {}\n\n{catalog}{notes}",
        ctx.book_title,
        ctx.outline.trim(),
        ctx.node_title,
        if ctx.synopsis.is_empty() {
            "(none)"
        } else {
            &ctx.synopsis
        },
        catalog = catalog::CATALOG,
        notes = if ctx.notes.is_empty() {
            String::new()
        } else {
            format!("\n\nReference notes:\n{}", ctx.notes)
        },
    );
    let selection = if ctx.selection.trim().is_empty() {
        "(no selection; work with the whole chapter)".to_string()
    } else {
        ctx.selection.clone()
    };
    let user = format!(
        "Chapter with paragraph IDs:\n<<<\n{}\n>>>\n\nSelected passage:\n<<<\n{}\n>>>\n\nTask: {}",
        ctx.chapter.trim(),
        selection,
        structured_task(action),
    );
    let mut request = ChatRequest::new(system, user);
    request.max_tokens = 2_000;
    request.temperature = Some(if matches!(action, Action::ShortForm | Action::Expand) {
        0.8
    } else {
        0.4
    });
    request.json = true;
    request
}

/// Book-wide rules a proofreading pass follows.
#[derive(Debug, Clone, Default)]
pub struct ProofreadRules {
    /// The book's spelling convention.
    pub spelling: Spelling,
    /// Codex names and terms that must never be "corrected".
    pub keep_terms: Vec<String>,
    /// Poetry: only fix typos; never touch punctuation, capitals or line breaks.
    pub poem: bool,
}

/// Builds a proofreading request for one chunk of a chapter. The chunk uses
/// the same `[pN]` paragraph IDs as the other structured requests.
pub fn build_proofread(chunk: &str, ctx: &PromptContext, rules: &ProofreadRules) -> ChatRequest {
    let kind = match ctx.template.as_str() {
        "fiction" => "a novel",
        "poem" => "a poetry collection",
        _ => "a non-fiction book",
    };
    let spelling = match rules.spelling {
        Spelling::Us => "US (color, organize, center)",
        Spelling::Uk => "UK (colour, organise, centre)",
    };
    let names = if rules.keep_terms.is_empty() {
        "(none)".to_string()
    } else {
        rules.keep_terms.join(", ")
    };
    let mut rules_text = format!(
        "You are proofreading, not rewriting. Fix only mistakes:\n\
- spelling, grammar, punctuation and typos;\n\
- repeated words and wrong word forms (their/there, its/it's);\n\
- inconsistent spelling of the same word within the chapter.\n\
Never change style, word choice, sentence structure or meaning. Do not reword.\n\n\
Spelling convention: {spelling}. Keep this convention throughout; never swap between US and UK spellings.\n\n\
Names and terms to keep exactly as written (never correct these): {names}\n\n\
Expression tags in square brackets (for example [laugh] or [short pause]) are performance directions. Keep every one exactly as written and in place; never add, remove or alter them.\n\n\
Text inside quotation marks is dialogue, which is often deliberately ungrammatical. Only fix obvious typos there; do not make dialogue grammatical."
    );
    if rules.poem {
        rules_text.push_str("\n\nThis is a poem. Fix typos only. Do not add or change punctuation, capitalisation or line breaks; breaking those rules is often intentional.");
    }
    let system = format!(
        "{VOICE}\n\n{rules_text}\n\nThe author is writing {kind} titled \"{}\".\n\n{catalog}",
        ctx.book_title,
        catalog = catalog::CATALOG,
    );
    let scope = if ctx.node_title.is_empty() {
        "this passage".to_string()
    } else {
        format!("this passage from \"{}\"", ctx.node_title)
    };
    let user = format!(
        "Proofread {scope}. Paragraph IDs are given as [pN] before each paragraph.\n<<<\n{}\n>>>\n\nReturn one correction component per fix. Each `original` must be the exact current text, short (usually one word or phrase), and must not include paragraph IDs. Use the paragraph ID it appears in. If there is nothing to fix, return an empty components list.",
        chunk.trim_end(),
    );
    let mut request = ChatRequest::new(system, user);
    request.max_tokens = 2_000;
    request.temperature = Some(0.0);
    request.json = true;
    request
}

fn structured_task(action: &Action) -> String {
    match action {
        Action::Proofread => "Return one correction component per fix. Each original must be the exact current text, short (usually one word or phrase), and must not include paragraph IDs. If there is nothing to fix, return an empty components list.".to_string(),
        Action::AskQuestions => "Ask the author 2–3 short, specific questions that would make the passage stronger. Return one questions component; include the paragraph ID when the questions are about one paragraph.".to_string(),
        Action::Cite => "Find factual claims that a careful reader would expect a source for. Return one issue component per claim, quoting the claim and saying what kind of source would support it. Do not invent sources. A fix may soften the claim; otherwise use null. If there is nothing to flag, return one text component saying \"Looks good, nothing to flag.\"".to_string(),
        Action::CheckArgument => "Assess the argument. Start with one short text component summarising the main gap, then return issue components with fixes where possible. If the argument is sound, return one text component saying \"Looks good, nothing to flag.\"".to_string(),
        Action::ShortForm => "Write three one-line hooks for a short video, each as its own text component. If the author asked to place them in the chapter, add one insert component; otherwise do not change the manuscript.".to_string(),
        Action::Tighten | Action::Clarify | Action::Expand => "Return one edit component for the selected passage, or one options component with 2–3 alternative rewrites. Keep the author's meaning and voice. The original text must match the selected passage exactly.".to_string(),
        Action::Dialogue => "Return one edit component or one options component for the selected dialogue. Keep what the characters say; make their voices distinct.".to_string(),
        Action::Chat(question) => format!("Answer the author's question: {question} Return one text component by default. Only return edit, insert or options components if the author asks you to change the text."),
        Action::Continuity => "Check the passage against the reference notes. Return issue components for conflicts, or one text component saying \"Looks good, nothing to flag.\"".to_string(),
        Action::Meter => "Return one text component with at most four short observations about meter and line lengths. Do not rewrite.".to_string(),
        Action::Sound => "Return one text component with at most four short observations about sound patterns. Do not rewrite.".to_string(),
        Action::Pacing => "Return one text component describing the pacing in 2–3 sentences. Do not rewrite.".to_string(),
        Action::Sequence => "Return one text component placing this poem in the collection sequence. Do not rewrite.".to_string(),
    }
}

/// Splits a numbered or bulleted list reply into items.
pub fn parse_list(reply: &str) -> Vec<String> {
    reply
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.trim_start_matches(|c: char| {
                c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | '•')
            })
            .trim()
            .to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

/// Cleans a rewrite reply: drops wrapping quotes or fences some models add.
pub fn clean_rewrite(reply: &str) -> String {
    let mut text = reply.trim();
    for fence in ["```", "<<<", ">>>"] {
        text = text
            .trim_start_matches(fence)
            .trim_end_matches(fence)
            .trim();
    }
    let quoted = (text.starts_with('"') && text.ends_with('"'))
        || (text.starts_with('“') && text.ends_with('”'));
    if quoted && text.chars().count() > 1 {
        let mut chars = text.chars();
        chars.next();
        chars.next_back();
        return chars.as_str().to_string();
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_prompts_ask_for_text_only() {
        let ctx = PromptContext {
            book_title: "Why We Wonder".into(),
            template: "nonfiction".into(),
            selection: "The gap has to be the right size.".into(),
            ..Default::default()
        };
        let req = build(&Action::Tighten, &ctx);
        assert!(req.system.contains("non-fiction book"));
        assert!(
            req.messages[0]
                .content
                .contains("Return only the revised passage")
        );
        let q = build(
            &Action::Meter,
            &PromptContext {
                template: "poem".into(),
                ..ctx
            },
        );
        assert!(q.messages[0].content.contains("Do not rewrite"));
    }

    #[test]
    fn parses_lists_and_cleans_rewrites() {
        assert_eq!(
            parse_list("1. First?\n2) Second?\n- Third"),
            vec!["First?", "Second?", "Third"]
        );
        assert_eq!(
            clean_rewrite("\"The gap must be the right size.\""),
            "The gap must be the right size."
        );
        assert_eq!(clean_rewrite("```\ntext\n```"), "text");
    }

    fn proofread_request(rules: ProofreadRules, template: &str) -> ChatRequest {
        let ctx = PromptContext {
            book_title: "Why We Wonder".into(),
            template: template.into(),
            node_title: "A Chapter".into(),
            ..Default::default()
        };
        build_proofread("[p1] Teh cat sat.\n", &ctx, &rules)
    }

    #[test]
    fn proofread_prompt_protects_codex_names_and_tags() {
        let request = proofread_request(
            ProofreadRules {
                keep_terms: vec!["Nyla".into(), "the Vale".into()],
                ..Default::default()
            },
            "fiction",
        );
        assert!(request.system.contains("Nyla, the Vale"));
        assert!(request.system.contains("never correct these"));
        assert!(request.system.contains("[laugh]"));
        assert!(request.system.contains("exactly as written"));
        assert!(request.system.contains("not rewriting"));
        assert!(request.system.contains("Do not reword"));
    }

    #[test]
    fn proofread_prompt_follows_the_books_spelling() {
        let us = proofread_request(
            ProofreadRules {
                spelling: Spelling::Us,
                ..Default::default()
            },
            "nonfiction",
        );
        assert!(us.system.contains("US (color, organize, center)"));
        let uk = proofread_request(
            ProofreadRules {
                spelling: Spelling::Uk,
                ..Default::default()
            },
            "nonfiction",
        );
        assert!(uk.system.contains("UK (colour, organise, centre)"));
        assert!(uk.system.contains("never swap between US and UK spellings"));
    }

    #[test]
    fn proofread_prompt_leaves_dialogue_alone() {
        let request = proofread_request(ProofreadRules::default(), "fiction");
        assert!(request.system.contains("quotation marks"));
        assert!(request.system.contains("Only fix obvious typos"));
        assert!(request.system.contains("deliberately ungrammatical"));
    }

    #[test]
    fn proofread_prompt_is_typos_only_for_poems() {
        let request = proofread_request(
            ProofreadRules {
                poem: true,
                ..Default::default()
            },
            "poem",
        );
        assert!(request.system.contains("Fix typos only"));
        assert!(request.system.contains("punctuation, capitalisation"));
        assert!(request.system.contains("line breaks"));
        assert!(
            request.messages[0]
                .content
                .contains("empty components list")
        );
    }
}
