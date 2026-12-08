//! The assistant rail: one conversation per chapter, structured reply cards,
//! and a composer backed by the streaming request machinery.
//!
//! The panel only asks for catalog-shaped JSON. Every edit a card performs goes
//! through `ChapterEditor`, so undo grouping, AI logging and the "provider may
//! not receive the whole manuscript" rule stay in one place.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, Focusable, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    Task, Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use nugget_ai::RequestHandle;
use nugget_ai::catalog::{Component, CorrectionItem, Reply, parse_corrections, parse_reply};
use nugget_ai::prompts::{self, Action, PromptContext, ProofreadRules};
use nugget_ai::providers::text_provider;
use nugget_ai::{AiConfig, AiEvent, AiRuntime, ProviderConfig, TextProvider};
use nugget_core::{AiLog, AiLogEntry, Ulid};
use nugget_editor::{ChapterEditor, Decoration, DecorationKind};
use nugget_platform::SecretStore;
use serde::{Deserialize, Serialize};

use crate::components::{icon, provider_badge};
use crate::proofread::{self, CorrectionStatus, ProofreadCorrection};
use crate::theme::AppTheme;

/// What the workspace tells the assistant about the open section.
#[derive(Debug, Clone, Default)]
pub struct AssistContext {
    pub root: PathBuf,
    pub book_title: String,
    pub template: String,
    pub outline: String,
    pub node: Option<Ulid>,
    pub node_title: String,
    pub synopsis: String,
}

/// Events the app handles because they affect the wider workspace.
#[derive(Clone)]
pub enum AssistantEvent {
    /// An inline rewrite request started for `range`.
    InlineStarted {
        range: Range<usize>,
    },
    /// The model returned a rewrite to show beside the selection.
    InlineReady {
        range: Range<usize>,
        original: String,
        replacement: String,
        reason: String,
        action: Action,
        provider: String,
        model: String,
        chars_sent: usize,
        chars_received: usize,
    },
    InlineFailed(String),
    /// A proofreading chunk finished; `done` of `total` are complete.
    ProofreadProgress {
        done: usize,
        total: usize,
    },
    /// Every chunk finished. `corrections` is empty when nothing needs fixing.
    ProofreadReady {
        corrections: Vec<ProofreadCorrection>,
        provider: String,
        model: String,
        chars_sent: usize,
        chars_received: usize,
    },
    ProofreadFailed(String),
    /// Open Settings → AI Providers (from a provider error card).
    OpenProviders,
    /// The author picked a provider in the assistant header; the app saves it.
    ProviderChanged {
        id: String,
    },
    /// The close button was pressed.
    Close,
}

impl gpui::EventEmitter<AssistantEvent> for AssistantPanel {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ThreadRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CardState {
    #[default]
    Open,
    Applied,
    Rejected,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CardLink {
    /// Show a button that opens Settings → AI Providers.
    Providers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ThreadCard {
    component: Component,
    #[serde(default)]
    state: CardState,
    /// An optional follow-up action for cards the app creates itself.
    #[serde(default)]
    link: Option<CardLink>,
    /// A collapsed card the author reopened to read the full content.
    #[serde(default)]
    expanded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ThreadMessage {
    role: ThreadRole,
    #[serde(default)]
    text: String,
    #[serde(default)]
    cards: Vec<ThreadCard>,
    #[serde(default)]
    action: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    chars_sent: usize,
    #[serde(default)]
    chars_received: usize,
}

impl ThreadMessage {
    /// A plain-text form used when earlier messages are sent as context.
    fn context_text(&self) -> String {
        if !self.text.is_empty() {
            return self.text.clone();
        }
        self.cards
            .iter()
            .map(|card| match &card.component {
                Component::Text { text } => text.clone(),
                Component::Edit {
                    original,
                    replacement,
                    ..
                } => format!("Edit: “{original}” → “{replacement}”"),
                Component::Correction {
                    original,
                    corrected,
                    ..
                } => format!("Correction: “{original}” → “{corrected}”"),
                Component::Insert { text, .. } => format!("Insert: {text}"),
                Component::Issue { problem, .. } => format!("Issue: {problem}"),
                Component::Questions { questions, .. } => {
                    format!("Questions: {}", questions.join(" "))
                }
                Component::Options { options, .. } => {
                    format!("Options: {}", options.join(" | "))
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Conversation {
    #[serde(default)]
    id: String,
    /// Unix seconds.
    #[serde(default)]
    created: i64,
    #[serde(default)]
    last_active: i64,
    #[serde(default)]
    messages: Vec<ThreadMessage>,
    #[serde(default)]
    summary: String,
    /// How many leading messages the summary already covers.
    #[serde(default)]
    summarized: usize,
}

impl Conversation {
    fn new() -> Self {
        let now = chrono::Utc::now().timestamp();
        Self {
            id: Ulid::generate().to_string(),
            created: now,
            last_active: now,
            messages: Vec::new(),
            summary: String::new(),
            summarized: 0,
        }
    }

    fn title(&self) -> String {
        self.messages
            .iter()
            .find(|message| message.role == ThreadRole::User && !message.text.is_empty())
            .map(|message| first_line(&message.text))
            .unwrap_or_else(|| "Conversation".to_string())
    }
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let mut short: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        short.push('…');
    }
    short
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct ThreadStore {
    /// One list per chapter, newest conversation first.
    #[serde(default)]
    chapters: BTreeMap<String, Vec<Conversation>>,
    /// The old single-thread-per-chapter format, migrated on load.
    #[serde(default, skip_serializing)]
    threads: BTreeMap<String, Vec<ThreadMessage>>,
}

impl ThreadStore {
    fn path(root: &Path) -> PathBuf {
        root.join("notes").join("threads.json")
    }

    fn load(root: &Path) -> Self {
        if root.as_os_str().is_empty() {
            return Self::default();
        }
        let path = Self::path(root);
        let mut store: Self = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if !store.threads.is_empty() {
            let now = chrono::Utc::now().timestamp();
            for (key, messages) in std::mem::take(&mut store.threads) {
                if messages.is_empty() {
                    continue;
                }
                let mut conversation = Conversation::new();
                conversation.created = now;
                conversation.last_active = now;
                conversation.messages = messages;
                store.chapters.entry(key).or_default().push(conversation);
            }
        }
        for list in store.chapters.values_mut() {
            list.truncate(20);
            if list.is_empty() {
                list.push(Conversation::new());
            }
        }
        store
    }

    fn current(&self, key: &str) -> Option<&Conversation> {
        self.chapters.get(key).and_then(|list| list.first())
    }

    fn ensure_current(&mut self, key: &str) -> &mut Conversation {
        let list = self.chapters.entry(key.to_string()).or_default();
        if list.is_empty() {
            list.push(Conversation::new());
        }
        &mut list[0]
    }

    /// Moves the current conversation into history and starts a fresh one.
    fn start_new(&mut self, key: &str) -> bool {
        let list = self.chapters.entry(key.to_string()).or_default();
        if list.first().is_some_and(|c| c.messages.is_empty()) {
            return false;
        }
        list.insert(0, Conversation::new());
        list.truncate(20);
        true
    }

    fn save(&self, root: &Path) {
        if root.as_os_str().is_empty() {
            return;
        }
        let path = Self::path(root);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if let Err(err) = std::fs::write(&path, text) {
                tracing::warn!("couldn't save assistant threads: {err}");
            }
        }
    }
}

struct ResolvedProvider {
    name: String,
    model: String,
    allow_full_manuscript: bool,
    provider: Arc<dyn TextProvider>,
}

struct InlinePending {
    range: Range<usize>,
    action: Action,
    chars_sent: usize,
}

struct EditorSelection {
    range: Range<usize>,
    selection: String,
}

struct QueuedAction {
    action: Action,
    selection: Option<(Range<usize>, String)>,
}

pub struct AssistantPanel {
    editor: Entity<ChapterEditor>,
    context: Rc<RefCell<AssistContext>>,
    runtime: Rc<AiRuntime>,
    config: AiConfig,
    secrets: Arc<dyn SecretStore>,
    rewrites_enabled: bool,
    template: String,
    input: Entity<TextareaState>,

    threads: ThreadStore,
    loaded_root: Option<PathBuf>,
    active_node: Option<Ulid>,
    /// The conversation being read from history, if any.
    viewing: Option<String>,
    history_open: bool,
    delete_conversation: Option<String>,

    running: bool,
    stream_text: String,
    handle: Option<RequestHandle>,
    task: Option<Task<()>>,
    pending_action: Option<Action>,
    pending_provider: String,
    pending_model: String,
    pending_chars: usize,
    clear_input: bool,

    /// A transient banner shown after a request fails; cleared by a timer.
    error: Option<String>,
    error_token: u64,

    last_selection: Range<usize>,
    ignore_selection: bool,
    /// The selection captured when a context-menu action ran, so focus moving
    /// to the menu or sidebar doesn't lose it.
    captured_selection: Option<(Range<usize>, String)>,
    queued: VecDeque<QueuedAction>,
    context_hover: bool,
    provider_menu_open: bool,
    menu_open: bool,
    provider_override: Option<String>,

    summary_running: bool,
    summary_task: Option<Task<()>>,

    inline_handle: Option<RequestHandle>,
    inline_task: Option<Task<()>>,
    inline_pending: Option<InlinePending>,
    inline_text: String,

    proofread_running: bool,
    proofread_task: Option<Task<()>>,
    /// Bumped to abandon an in-flight run when the author cancels it.
    proofread_token: u64,
}

impl AssistantPanel {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        editor: Entity<ChapterEditor>,
        context: Rc<RefCell<AssistContext>>,
        runtime: Rc<AiRuntime>,
        config: AiConfig,
        secrets: Arc<dyn SecretStore>,
        rewrites_enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Ask about this chapter…")
                .auto_grow(1, 6)
        });
        cx.subscribe(
            &input,
            |this: &mut Self, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => this.send_draft(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )
        .detach();
        Self {
            editor,
            context,
            runtime,
            config,
            secrets,
            rewrites_enabled,
            template: String::new(),
            input,
            threads: ThreadStore::default(),
            loaded_root: None,
            active_node: None,
            viewing: None,
            history_open: false,
            delete_conversation: None,
            running: false,
            stream_text: String::new(),
            handle: None,
            task: None,
            pending_action: None,
            pending_provider: String::new(),
            pending_model: String::new(),
            pending_chars: 0,
            clear_input: false,
            error: None,
            error_token: 0,
            last_selection: 0..0,
            ignore_selection: false,
            captured_selection: None,
            queued: VecDeque::new(),
            context_hover: false,
            provider_menu_open: false,
            menu_open: false,
            provider_override: None,
            summary_running: false,
            summary_task: None,
            inline_handle: None,
            inline_task: None,
            inline_pending: None,
            inline_text: String::new(),
            proofread_running: false,
            proofread_task: None,
            proofread_token: 0,
        }
    }

    pub(crate) fn set_rewrites_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.rewrites_enabled = enabled;
        cx.notify();
    }

    pub(crate) fn set_template(&mut self, template: &str, cx: &mut Context<Self>) {
        self.template = template.to_string();
        cx.notify();
    }

    pub(crate) fn set_config(&mut self, config: AiConfig, cx: &mut Context<Self>) {
        if self
            .provider_override
            .as_ref()
            .is_some_and(|id| !config.providers.contains_key(id))
        {
            self.provider_override = None;
        }
        self.config = config;
        cx.notify();
    }

    /// Restores the provider choice saved with the app settings.
    pub(crate) fn set_provider_override(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.provider_override = id.filter(|id| self.config.providers.contains_key(id));
        cx.notify();
    }

    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.handle = None;
        self.task = None;
        self.running = false;
        self.stream_text.clear();
        self.inline_handle = None;
        self.inline_task = None;
        self.inline_pending = None;
        self.inline_text.clear();
        self.threads = ThreadStore::default();
        self.loaded_root = None;
        self.active_node = None;
        self.viewing = None;
        self.history_open = false;
        self.delete_conversation = None;
        self.summary_task = None;
        self.summary_running = false;
        self.clear_input = true;
        cx.notify();
    }

    pub(crate) fn run_sidebar_with(
        &mut self,
        action: Action,
        selection: Option<(Range<usize>, String)>,
        cx: &mut Context<Self>,
    ) {
        self.captured_selection = selection;
        self.send_action(action, cx);
    }

    pub(crate) fn send_message(&mut self, cx: &mut Context<Self>) {
        self.send_draft(cx);
    }

    // Inline rewrites are kept for a future trigger; the right-click menu now
    // sends these actions to the sidebar instead.
    #[allow(dead_code)]
    pub(crate) fn run_inline(&mut self, action: Action, cx: &mut Context<Self>) {
        let EditorSelection { range, selection } = self.inline_selection(cx);
        if selection.trim().is_empty() {
            cx.emit(AssistantEvent::InlineFailed(
                "Select a passage first.".into(),
            ));
            return;
        }
        let resolved = match self.resolve_provider(&action) {
            Ok(provider) => provider,
            Err(message) => {
                cx.emit(AssistantEvent::InlineFailed(message));
                return;
            }
        };
        let (chapter, _) = self.prompt_context(cx, resolved.allow_full_manuscript);
        let ctx = self.context.borrow().clone();
        let prompt_ctx = PromptContext {
            book_title: ctx.book_title,
            template: ctx.template,
            outline: ctx.outline,
            node_title: ctx.node_title,
            synopsis: ctx.synopsis,
            selection,
            chapter,
            ..PromptContext::default()
        };
        let request = prompts::build_structured(&action, &prompt_ctx);
        let chars_sent = request.chars();
        self.inline_pending = Some(InlinePending {
            range: range.clone(),
            action,
            chars_sent,
        });
        self.inline_text.clear();
        cx.emit(AssistantEvent::InlineStarted { range });
        self.start_inline(resolved, request, cx);
    }

    #[allow(dead_code)]
    fn inline_selection(&self, cx: &Context<Self>) -> EditorSelection {
        let editor = self.editor.read(cx);
        let mut range = editor.selected_range();
        if range.is_empty() {
            range = editor.doc().block_at(editor.cursor_offset()).range;
        }
        let selection = editor.doc().slice(range.clone());
        EditorSelection { range, selection }
    }

    /// Proofreads the selection (or the whole chapter) in paragraph-sized
    /// chunks and emits the individual corrections as they arrive.
    pub(crate) fn run_proofread(
        &mut self,
        scope: Option<Range<usize>>,
        rules: ProofreadRules,
        cx: &mut Context<Self>,
    ) {
        if self.proofread_running {
            self.proofread_task = None;
            self.proofread_running = false;
        }
        let resolved = match self.resolve_provider(&Action::Proofread) {
            Ok(provider) => provider,
            Err(message) => {
                cx.emit(AssistantEvent::ProofreadFailed(message));
                return;
            }
        };
        let blocks = self.editor.read(cx).doc().blocks();
        let units = proofread::units_for_scope(&blocks, scope.as_ref());
        if units.is_empty() {
            cx.emit(AssistantEvent::ProofreadReady {
                corrections: Vec::new(),
                provider: resolved.name,
                model: resolved.model,
                chars_sent: 0,
                chars_received: 0,
            });
            return;
        }
        let chunks = proofread::chunks(units, proofread::CHUNK_CHARS);
        let total = chunks.len();
        let context = self.context.borrow().clone();
        let prompt_ctx = PromptContext {
            book_title: context.book_title,
            template: context.template,
            node_title: context.node_title,
            ..PromptContext::default()
        };
        let runtime = self.runtime.clone();
        let provider = resolved.provider;
        let provider_name = resolved.name;
        let model = resolved.model;
        self.proofread_running = true;
        self.proofread_token = self.proofread_token.wrapping_add(1);
        let token = self.proofread_token;
        self.proofread_task = Some(cx.spawn(async move |this, cx| {
            let mut corrections: Vec<ProofreadCorrection> = Vec::new();
            let mut chars_sent = 0;
            let mut chars_received = 0;
            for (index, chunk) in chunks.iter().enumerate() {
                let request =
                    prompts::build_proofread(&proofread::render_chunk(chunk), &prompt_ctx, &rules);
                chars_sent += request.chars();
                let (rx, handle) = runtime.stream(provider.clone(), request);
                let mut raw = String::new();
                while let Ok(event) = rx.recv_async().await {
                    match event {
                        AiEvent::Delta(text) => raw.push_str(&text),
                        AiEvent::Done { text } => {
                            raw = text;
                            break;
                        }
                        AiEvent::Failed(err) => {
                            drop(handle);
                            let message = err.to_string();
                            let _ = this.update(cx, |panel, cx| {
                                if panel.proofread_token != token {
                                    return;
                                }
                                panel.proofread_running = false;
                                cx.emit(AssistantEvent::ProofreadFailed(message));
                                cx.notify();
                            });
                            return;
                        }
                    }
                }
                drop(handle);
                chars_received += raw.chars().count();
                for fix in parse_corrections(&raw) {
                    if let Some(correction) = resolve_correction(chunk, fix)
                        && !corrections.iter().any(|existing| {
                            existing.paragraph == correction.paragraph
                                && existing.range == correction.range
                                && existing.corrected == correction.corrected
                        })
                    {
                        corrections.push(correction);
                    }
                }
                let done = index + 1;
                let _ = this.update(cx, |panel, cx| {
                    if panel.proofread_token != token {
                        return;
                    }
                    panel.proofread_running = done < total;
                    cx.emit(AssistantEvent::ProofreadProgress { done, total });
                    cx.notify();
                });
            }
            let _ = this.update(cx, |panel, cx| {
                if panel.proofread_token != token {
                    return;
                }
                panel.proofread_running = false;
                cx.emit(AssistantEvent::ProofreadReady {
                    corrections,
                    provider: provider_name,
                    model,
                    chars_sent,
                    chars_received,
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Stops an in-flight proofreading run and ignores anything it already
    /// queued to report.
    pub(crate) fn cancel_proofread(&mut self, cx: &mut Context<Self>) {
        self.proofread_running = false;
        self.proofread_task = None;
        self.proofread_token = self.proofread_token.wrapping_add(1);
        cx.notify();
    }

    fn send_draft(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let text = self.input.read(cx).text().to_string();
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.clear_input = true;
        self.send_action(Action::Chat(text), cx);
    }

    fn sync_thread(&mut self) {
        let (root, node) = {
            let ctx = self.context.borrow();
            (ctx.root.clone(), ctx.node)
        };
        if self.loaded_root.as_ref() != Some(&root) {
            self.threads = ThreadStore::load(&root);
            self.loaded_root = Some(root);
            self.active_node = None;
        }
        if self.active_node != node {
            self.active_node = node;
            self.ignore_selection = false;
            self.last_selection = 0..0;
            self.viewing = None;
            self.history_open = false;
            self.delete_conversation = None;
            if let Some(node) = node {
                let key = node.to_string();
                self.threads.ensure_current(&key);
                self.maybe_rotate(&key);
            }
        }
    }

    fn maybe_rotate(&mut self, key: &str) {
        if self.running {
            return;
        }
        let now = chrono::Utc::now().timestamp();
        let Some(conversation) = self.threads.current(key) else {
            return;
        };
        if !conversation.messages.is_empty() && now - conversation.last_active > 24 * 60 * 60 {
            self.threads.start_new(key);
            self.viewing = None;
            self.save_threads();
        }
    }

    fn thread_key(&self) -> String {
        self.context
            .borrow()
            .node
            .map(|node| node.to_string())
            .unwrap_or_default()
    }

    fn messages(&self) -> &[ThreadMessage] {
        let key = self.thread_key();
        let Some(list) = self.threads.chapters.get(&key) else {
            return &[];
        };
        if let Some(viewing) = &self.viewing
            && let Some(conversation) = list.iter().find(|c| &c.id == viewing)
        {
            return &conversation.messages;
        }
        list.first()
            .map(|conversation| conversation.messages.as_slice())
            .unwrap_or(&[])
    }

    fn messages_mut(&mut self) -> &mut Vec<ThreadMessage> {
        let key = self.thread_key();
        let conversation = self.threads.ensure_current(&key);
        conversation.last_active = chrono::Utc::now().timestamp();
        &mut conversation.messages
    }

    fn is_read_only(&self) -> bool {
        self.viewing.is_some()
    }

    fn save_threads(&self) {
        if let Some(root) = &self.loaded_root {
            self.threads.save(root);
        }
    }

    fn new_conversation(&mut self, cx: &mut Context<Self>) {
        let key = self.thread_key();
        if self.threads.start_new(&key) {
            self.viewing = None;
            self.history_open = false;
            self.save_threads();
            cx.notify();
        }
    }

    /// Opens a fresh conversation from the app-level keyboard shortcut.
    pub(crate) fn begin_new_conversation(&mut self, cx: &mut Context<Self>) {
        self.new_conversation(cx);
    }

    /// Closes any open assistant popover (history, provider menu, overflow).
    /// Returns whether anything was open, so Esc can fall through otherwise.
    pub(crate) fn dismiss_overlays(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.history_open
            || self.delete_conversation.is_some()
            || self.provider_menu_open
            || self.menu_open;
        self.history_open = false;
        self.delete_conversation = None;
        self.provider_menu_open = false;
        self.menu_open = false;
        if had {
            cx.notify();
        }
        had
    }

    /// Reopens a collapsed card so the author can read the full content.
    fn expand_card(&mut self, message: usize, card: usize, cx: &mut Context<Self>) {
        let key = self.thread_key();
        let viewing = self.viewing.clone();
        if let Some(list) = self.threads.chapters.get_mut(&key) {
            let index = viewing
                .as_ref()
                .and_then(|id| list.iter().position(|conversation| &conversation.id == id))
                .unwrap_or(0)
                .min(list.len().saturating_sub(1));
            if let Some(conversation) = list.get_mut(index)
                && let Some(entry) = conversation
                    .messages
                    .get_mut(message)
                    .and_then(|message| message.cards.get_mut(card))
            {
                entry.expanded = true;
            }
        }
        self.save_threads();
        cx.notify();
    }

    fn open_conversation(&mut self, id: String, cx: &mut Context<Self>) {
        self.viewing = Some(id);
        self.history_open = false;
        cx.notify();
    }

    fn back_to_current(&mut self, cx: &mut Context<Self>) {
        self.viewing = None;
        cx.notify();
    }

    fn delete_conversation_now(&mut self, id: String, cx: &mut Context<Self>) {
        let key = self.thread_key();
        if let Some(list) = self.threads.chapters.get_mut(&key)
            && let Some(index) = list.iter().position(|c| c.id == id)
            && index > 0
        {
            list.remove(index);
        }
        if self.viewing.as_deref() == Some(id.as_str()) {
            self.viewing = None;
        }
        self.delete_conversation = None;
        self.save_threads();
        cx.notify();
    }

    /// Prior messages and the stored summary for the model context.
    fn conversation_context(&self) -> (String, Vec<nugget_ai::Message>) {
        let key = self.thread_key();
        let Some(conversation) = self.threads.current(&key) else {
            return (String::new(), Vec::new());
        };
        let summary = conversation.summary.clone();
        let start = conversation.messages.len().saturating_sub(16);
        let messages = conversation.messages[start..]
            .iter()
            .filter_map(|message| {
                let content = message.context_text();
                if content.trim().is_empty() {
                    return None;
                }
                Some(nugget_ai::Message {
                    role: if message.role == ThreadRole::User {
                        nugget_ai::Role::User
                    } else {
                        nugget_ai::Role::Assistant
                    },
                    content,
                })
            })
            .collect();
        (summary, messages)
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.handle = None;
        self.task = None;
        self.running = false;
        self.stream_text.clear();
        self.push_assistant_text("Stopped.".into(), false);
        cx.notify();
        self.drain_queue(cx);
    }

    /// Show a transient error banner and clear it a few seconds later.
    fn show_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error = Some(message.into());
        self.error_token = self.error_token.wrapping_add(1);
        let token = self.error_token;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let _ = this.update(cx, |panel, cx| {
                if panel.error_token == token {
                    panel.error = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn push_user_text(&mut self, text: String) {
        self.messages_mut().push(ThreadMessage {
            role: ThreadRole::User,
            text,
            cards: Vec::new(),
            action: String::new(),
            provider: String::new(),
            model: String::new(),
            chars_sent: 0,
            chars_received: 0,
        });
        self.save_threads();
    }

    fn push_assistant_text(&mut self, text: String, providers_link: bool) {
        let provider = self.pending_provider.clone();
        let model = self.pending_model.clone();
        let chars_sent = self.pending_chars;
        self.messages_mut().push(ThreadMessage {
            role: ThreadRole::Assistant,
            text: String::new(),
            cards: vec![ThreadCard {
                component: Component::Text { text },
                state: CardState::Open,
                link: providers_link.then_some(CardLink::Providers),
                expanded: false,
            }],
            action: String::new(),
            provider,
            model,
            chars_sent,
            chars_received: 0,
        });
        self.save_threads();
    }

    fn send_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.running {
            self.queued.push_back(QueuedAction {
                action,
                selection: self.captured_selection.clone(),
            });
            cx.notify();
            return;
        }
        self.start_action(action, cx);
    }

    fn drain_queue(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        if let Some(next) = self.queued.pop_front() {
            self.captured_selection = next.selection;
            self.start_action(next.action, cx);
        }
    }

    fn start_action(&mut self, action: Action, cx: &mut Context<Self>) {
        self.sync_thread();
        // A new request always belongs to the current conversation, even if the
        // author was browsing history when it was triggered.
        self.viewing = None;
        self.history_open = false;
        let resolved = match self.resolve_provider(&action) {
            Ok(provider) => provider,
            Err(message) => {
                self.push_assistant_text(message, true);
                cx.notify();
                self.drain_queue(cx);
                return;
            }
        };
        let label = action_label(&action);
        let (summary, history) = self.conversation_context();
        self.push_user_text(label);
        let (chapter, selection) = self.prompt_context(cx, resolved.allow_full_manuscript);
        let ctx = self.context.borrow().clone();
        let prompt_ctx = PromptContext {
            book_title: ctx.book_title,
            template: ctx.template,
            outline: ctx.outline,
            node_title: ctx.node_title,
            synopsis: ctx.synopsis,
            before: String::new(),
            selection,
            after: String::new(),
            chapter,
            notes: String::new(),
        };
        let mut request = prompts::build_structured(&action, &prompt_ctx);
        if !summary.is_empty() || !history.is_empty() {
            let mut messages = Vec::new();
            if !summary.is_empty() {
                messages.push(nugget_ai::Message::user(format!(
                    "Summary of the earlier conversation:\n{summary}"
                )));
                messages.push(nugget_ai::Message::assistant("Understood."));
            }
            messages.extend(history);
            messages.extend(request.messages);
            request.messages = messages;
        }
        self.pending_chars = request.chars();
        self.pending_provider = resolved.name.clone();
        self.pending_model = resolved.model.clone();
        self.pending_action = Some(action.clone());
        self.stream_text.clear();
        self.running = true;
        let (rx, handle) = self.runtime.stream(resolved.provider, request);
        self.handle = Some(handle);
        self.task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let finished = !matches!(event, AiEvent::Delta(_));
                let _ = this.update(cx, |this, cx| {
                    match event {
                        AiEvent::Delta(text) => this.stream_text.push_str(&text),
                        AiEvent::Done { .. } => this.finish_reply(cx),
                        AiEvent::Failed(err) => {
                            this.running = false;
                            this.show_error(format!("Couldn't reach the model: {err}"), cx);
                            this.drain_queue(cx);
                        }
                    }
                    cx.notify();
                });
                if finished {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn finish_reply(&mut self, cx: &mut Context<Self>) {
        self.running = false;
        self.handle = None;
        let raw = std::mem::take(&mut self.stream_text);
        let reply = parse_reply(&raw).unwrap_or_else(|| {
            let text = clean_plain(&raw);
            Reply::text(if text.trim().is_empty() {
                "The model returned an empty reply.".to_string()
            } else {
                friendly_none(text)
            })
        });
        let cards = reply
            .components
            .into_iter()
            .map(|component| ThreadCard {
                component: normalize_component(component),
                state: CardState::Open,
                link: None,
                expanded: false,
            })
            .collect();
        let action = self
            .pending_action
            .as_ref()
            .map(|action| action.id().to_string())
            .unwrap_or_default();
        let provider = self.pending_provider.clone();
        let model = self.pending_model.clone();
        let chars_sent = self.pending_chars;
        self.messages_mut().push(ThreadMessage {
            role: ThreadRole::Assistant,
            text: String::new(),
            cards,
            action,
            provider,
            model,
            chars_sent,
            chars_received: raw.chars().count(),
        });
        self.save_threads();
        self.pending_action = None;
        cx.notify();
        self.maybe_summarize(cx);
        self.drain_queue(cx);
    }

    /// Rolls older messages into a stored summary once a conversation grows.
    fn maybe_summarize(&mut self, cx: &mut Context<Self>) {
        if self.summary_running {
            return;
        }
        let key = self.thread_key();
        let Some(conversation) = self.threads.current(&key) else {
            return;
        };
        if conversation.messages.len() <= 20 {
            return;
        }
        let older_end = conversation.messages.len() - 16;
        if older_end <= conversation.summarized {
            return;
        }
        let older: Vec<String> = conversation.messages[conversation.summarized..older_end]
            .iter()
            .map(ThreadMessage::context_text)
            .filter(|text| !text.trim().is_empty())
            .collect();
        if older.is_empty() {
            return;
        }
        let summarized_to = older_end;
        let previous = conversation.summary.clone();
        let resolved = match self.resolve_provider(&Action::Chat(String::new())) {
            Ok(provider) => provider,
            Err(_) => return,
        };
        let mut prompt = String::new();
        if !previous.is_empty() {
            prompt.push_str("Existing summary:\n");
            prompt.push_str(&previous);
            prompt.push_str("\n\n");
        }
        prompt.push_str("New messages to fold in:\n");
        prompt.push_str(&older.join("\n"));
        let request = nugget_ai::ChatRequest::new(
            "Summarise this writing conversation in 100 words or fewer. Keep decisions, edits and open questions.",
            prompt,
        );
        self.summary_running = true;
        let (rx, _handle) = self.runtime.stream(resolved.provider, request);
        self.summary_task = Some(cx.spawn(async move |this, cx| {
            let mut text = String::new();
            while let Ok(event) = rx.recv_async().await {
                match event {
                    AiEvent::Delta(delta) => text.push_str(&delta),
                    AiEvent::Done { .. } | AiEvent::Failed(_) => break,
                }
            }
            let _ = this.update(cx, |panel, cx| {
                panel.summary_running = false;
                if !text.trim().is_empty() {
                    let key = panel.thread_key();
                    if let Some(conversation) = panel
                        .threads
                        .chapters
                        .get_mut(&key)
                        .and_then(|list| list.first_mut())
                    {
                        conversation.summary = text.trim().to_string();
                        conversation.summarized = conversation
                            .summarized
                            .max(summarized_to)
                            .min(conversation.messages.len());
                    }
                    panel.save_threads();
                }
                cx.notify();
            });
        }));
    }

    fn prompt_context(&self, cx: &Context<Self>, allow_full_manuscript: bool) -> (String, String) {
        let editor = self.editor.read(cx);
        let blocks = editor.doc().blocks();
        let captured = if self.ignore_selection {
            None
        } else {
            self.captured_selection.clone()
        };
        let range = captured
            .as_ref()
            .map(|(range, _)| range.clone())
            .unwrap_or_else(|| editor.selected_range());
        let use_selection = !self.ignore_selection && !range.is_empty();
        let mut selection = if let Some((_, text)) = &captured {
            text.clone()
        } else if use_selection {
            editor.doc().slice(range.clone())
        } else {
            String::new()
        };
        let mut chapter = String::new();
        if allow_full_manuscript {
            for (index, block) in blocks.iter().enumerate() {
                if block.text.trim().is_empty() {
                    continue;
                }
                chapter.push_str(&format!("[p{}] {}\n\n", index + 1, block.text));
            }
        } else {
            // Providers marked not to receive the manuscript only get the
            // selection and its paragraph, never the whole chapter.
            let index = editor.doc().block_index_at(range.start);
            if let Some(block) = blocks.get(index) {
                chapter.push_str(&format!("[p{}] {}\n", index + 1, block.text));
                if selection.trim().is_empty() {
                    selection = block.text.clone();
                }
            }
        }
        (chapter, selection)
    }

    fn resolve_provider(&self, _action: &Action) -> Result<ResolvedProvider, String> {
        let config: ProviderConfig = if let Some(id) = &self.provider_override {
            self.config
                .providers
                .get(id)
                .cloned()
                .ok_or_else(|| format!("{id} isn't configured."))?
        } else {
            self.config
                .default_text_provider()
                .map(|(_, config)| config.clone())
                .map_err(|err| err.to_string())?
        };
        let key = self
            .secrets
            .get(&config.key_name)
            .map_err(|_| format!("Add your {} API key in AI Providers.", config.name))?;
        let provider = text_provider(&config, key).map_err(|err| err.to_string())?;
        Ok(ResolvedProvider {
            name: config.name.clone(),
            model: config.model.clone(),
            allow_full_manuscript: config.allow_full_manuscript,
            provider,
        })
    }

    fn provider_id(&self) -> Option<String> {
        if let Some(id) = &self.provider_override {
            if self.config.providers.contains_key(id) {
                return Some(id.clone());
            }
        }
        self.config
            .default_text_provider()
            .ok()
            .map(|(id, _)| id.to_string())
    }

    /// The provider the author picked in the workspace header, falling back to
    /// the default text provider. Other panels (the cover studio) use this so
    /// they follow the same model the author is writing with.
    pub(crate) fn selected_provider_id(&self) -> Option<String> {
        self.provider_id()
    }

    fn provider_label(&self) -> String {
        self.provider_id()
            .and_then(|id| {
                self.config
                    .providers
                    .get(&id)
                    .map(|config| config.name.clone())
            })
            .unwrap_or_else(|| "No provider".into())
    }

    #[allow(dead_code)]
    fn start_inline(
        &mut self,
        resolved: ResolvedProvider,
        request: nugget_ai::ChatRequest,
        cx: &mut Context<Self>,
    ) {
        let (rx, handle) = self.runtime.stream(resolved.provider, request);
        self.inline_handle = Some(handle);
        let model = resolved.model;
        let provider = resolved.name;
        self.inline_task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let finished = !matches!(event, AiEvent::Delta(_));
                let _ = this.update(cx, |this, cx| match event {
                    AiEvent::Delta(text) => this.inline_text.push_str(&text),
                    AiEvent::Done { .. } => this.finish_inline(&provider, &model, cx),
                    AiEvent::Failed(err) => {
                        cx.emit(AssistantEvent::InlineFailed(err.to_string()));
                        this.inline_pending = None;
                    }
                });
                if finished {
                    break;
                }
            }
        }));
    }

    #[allow(dead_code)]
    fn finish_inline(&mut self, provider: &str, model: &str, cx: &mut Context<Self>) {
        let raw = std::mem::take(&mut self.inline_text);
        let Some(pending) = self.inline_pending.take() else {
            return;
        };
        let Some(reply) = parse_reply(&raw) else {
            cx.emit(AssistantEvent::InlineFailed(
                "The model didn't return a rewrite.".into(),
            ));
            return;
        };
        let mut found = None;
        for component in reply.components {
            match component {
                Component::Edit {
                    original,
                    replacement,
                    reason,
                    ..
                } => {
                    found = Some((original, replacement, reason, pending.action.clone()));
                    break;
                }
                Component::Options {
                    original, options, ..
                } => {
                    if let Some(first) = options.into_iter().next() {
                        found = Some((
                            original,
                            first,
                            "Alternative rewrite".to_string(),
                            pending.action.clone(),
                        ));
                        break;
                    }
                }
                _ => {}
            }
        }
        match found {
            Some((original, replacement, reason, action)) => {
                cx.emit(AssistantEvent::InlineReady {
                    range: pending.range,
                    original,
                    replacement,
                    reason,
                    action,
                    provider: provider.to_string(),
                    model: model.to_string(),
                    chars_sent: pending.chars_sent,
                    chars_received: raw.chars().count(),
                });
            }
            None => cx.emit(AssistantEvent::InlineFailed(
                "The model didn't return a rewrite.".into(),
            )),
        }
    }

    // ---------------------------------------------------------- card actions

    fn resolve(
        &self,
        cx: &Context<Self>,
        paragraph: Option<&str>,
        needle: &str,
    ) -> Option<Range<usize>> {
        let editor = self.editor.read(cx);
        let blocks = editor.doc().blocks();
        let preferred = paragraph
            .and_then(|id| id.trim().strip_prefix('p'))
            .and_then(|number| number.parse::<usize>().ok())
            .and_then(|number| number.checked_sub(1));

        if !needle.trim().is_empty() {
            if let Some(index) = preferred
                && blocks
                    .get(index)
                    .is_some_and(|block| block.text.contains(needle))
            {
                let block = &blocks[index];
                let local = block.text.find(needle)?;
                return Some(block.range.start + local..block.range.start + local + needle.len());
            }
            if let Some(block) = blocks.iter().find(|block| block.text.contains(needle)) {
                let local = block.text.find(needle)?;
                return Some(block.range.start + local..block.range.start + local + needle.len());
            }
            return None;
        }

        preferred
            .and_then(|index| blocks.get(index).map(|block| block.range.clone()))
            .or_else(|| blocks.first().map(|block| block.range.clone()))
    }

    fn paragraph_range(
        &self,
        cx: &Context<Self>,
        paragraph: Option<&str>,
        needle: &str,
    ) -> Option<Range<usize>> {
        self.resolve(cx, paragraph, needle)
    }

    fn set_card_state(&mut self, message: usize, card: usize, state: CardState) {
        if let Some(message) = self.messages_mut().get_mut(message)
            && let Some(card) = message.cards.get_mut(card)
        {
            card.state = state;
        }
        self.save_threads();
    }

    fn apply_edit(
        &mut self,
        message: usize,
        card: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let Some(entry) = thread.cards.get(card) else {
            return;
        };
        let (paragraph, original, replacement) = match &entry.component {
            Component::Edit {
                paragraph,
                original,
                replacement,
                ..
            } => (
                Some(paragraph.as_str()),
                original.as_str(),
                replacement.clone(),
            ),
            _ => return,
        };
        let Some(range) = self.resolve(cx, paragraph, original) else {
            self.set_card_state(message, card, CardState::Stale);
            cx.notify();
            return;
        };
        let applied = self.editor.update(cx, |editor, cx| {
            editor.apply_suggestion(range, &replacement, window, cx)
        });
        if applied {
            self.set_card_state(message, card, CardState::Applied);
            self.log_card(message, "edit", true);
        } else {
            self.set_card_state(message, card, CardState::Stale);
        }
        cx.notify();
    }

    fn apply_fix(
        &mut self,
        message: usize,
        card: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let Some(entry) = thread.cards.get(card) else {
            return;
        };
        let (paragraph, fix) = match &entry.component {
            Component::Issue { paragraph, fix, .. } => (Some(paragraph.as_str()), fix.clone()),
            _ => return,
        };
        let Some(fix) = fix else {
            return;
        };
        let Some(range) = self.resolve(cx, paragraph, &fix.original) else {
            self.set_card_state(message, card, CardState::Stale);
            cx.notify();
            return;
        };
        let applied = self.editor.update(cx, |editor, cx| {
            editor.apply_suggestion(range, &fix.replacement, window, cx)
        });
        if applied {
            self.set_card_state(message, card, CardState::Applied);
            self.log_card(message, "issue_fix", true);
        } else {
            self.set_card_state(message, card, CardState::Stale);
        }
        cx.notify();
    }

    fn use_option(
        &mut self,
        message: usize,
        card: usize,
        option: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let Some(entry) = thread.cards.get(card) else {
            return;
        };
        let (paragraph, original, text) = match &entry.component {
            Component::Options {
                paragraph,
                original,
                options,
            } => (
                Some(paragraph.as_str()),
                original.as_str(),
                options.get(option).cloned(),
            ),
            _ => return,
        };
        let Some(text) = text else {
            return;
        };
        let Some(range) = self.resolve(cx, paragraph, original) else {
            self.set_card_state(message, card, CardState::Stale);
            cx.notify();
            return;
        };
        let applied = self.editor.update(cx, |editor, cx| {
            editor.apply_suggestion(range, &text, window, cx)
        });
        if applied {
            self.set_card_state(message, card, CardState::Applied);
            self.log_card(message, "option", true);
        } else {
            self.set_card_state(message, card, CardState::Stale);
        }
        cx.notify();
    }

    fn apply_insert(
        &mut self,
        message: usize,
        card: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let Some(entry) = thread.cards.get(card) else {
            return;
        };
        let (paragraph, at_cursor, text) = match &entry.component {
            Component::Insert {
                paragraph,
                at_cursor,
                text,
            } => (paragraph.as_deref(), *at_cursor, text.clone()),
            _ => return,
        };
        let range = if at_cursor || paragraph.is_none() {
            self.editor.read(cx).selected_range()
        } else if let Some(range) = self.paragraph_range(cx, paragraph, "") {
            range.end..range.end
        } else {
            self.set_card_state(message, card, CardState::Stale);
            cx.notify();
            return;
        };
        let text = if at_cursor || paragraph.is_none() {
            text
        } else {
            format!("\n{text}")
        };
        let applied = self.editor.update(cx, |editor, cx| {
            editor.apply_suggestion(range, &text, window, cx)
        });
        if applied {
            self.set_card_state(message, card, CardState::Applied);
            self.log_card(message, "insert", true);
        } else {
            self.set_card_state(message, card, CardState::Stale);
        }
        cx.notify();
    }

    fn reject_card(&mut self, message: usize, card: usize, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        self.set_card_state(message, card, CardState::Rejected);
        self.log_card(message, "reject", false);
        cx.notify();
    }

    fn jump_to(&mut self, message: usize, card: usize, cx: &mut Context<Self>) {
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let Some(entry) = thread.cards.get(card) else {
            return;
        };
        let (paragraph, start) = match &entry.component {
            Component::Edit {
                paragraph,
                original,
                ..
            } => (Some(paragraph.as_str()), original.as_str()),
            Component::Insert { paragraph, .. } => (paragraph.as_deref(), ""),
            Component::Issue {
                paragraph, quote, ..
            } => (Some(paragraph.as_str()), quote.as_str()),
            Component::Questions { paragraph, .. } => (paragraph.as_deref(), ""),
            Component::Options {
                paragraph,
                original,
                ..
            } => (Some(paragraph.as_str()), original.as_str()),
            _ => return,
        };
        if let Some(range) = self.paragraph_range(cx, paragraph, start) {
            let target = if start.is_empty() {
                range.start..range.start
            } else {
                range
            };
            self.editor
                .update(cx, |editor, cx| editor.set_selection(target, cx));
        }
    }

    fn accept_all(&mut self, message: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let Some(thread) = self.messages().get(message).cloned() else {
            return;
        };
        let mut edits = Vec::new();
        let mut cards = Vec::new();
        for (index, entry) in thread.cards.iter().enumerate() {
            if entry.state != CardState::Open {
                continue;
            }
            if let Component::Edit {
                paragraph,
                original,
                replacement,
                ..
            } = &entry.component
            {
                if let Some(range) = self.resolve(cx, Some(paragraph), original) {
                    edits.push((range, replacement.clone()));
                    cards.push(index);
                }
            }
        }
        if edits.len() < 2 {
            return;
        }
        let applied = self
            .editor
            .update(cx, |editor, cx| editor.apply_suggestions(edits, window, cx));
        if applied {
            for index in cards {
                self.set_card_state(message, index, CardState::Applied);
                self.log_card(message, "edit", true);
            }
        }
        cx.notify();
    }

    fn log_card(&self, message: usize, action: &str, applied: bool) {
        let Some(thread) = self.messages().get(message) else {
            return;
        };
        let ctx = self.context.borrow();
        if ctx.root.as_os_str().is_empty() {
            return;
        }
        let entry = AiLogEntry {
            at: chrono::Utc::now(),
            node: ctx.node,
            action: action.to_string(),
            provider: thread.provider.clone(),
            model: thread.model.clone(),
            chars_sent: thread.chars_sent,
            chars_received: thread.chars_received,
            applied,
        };
        if let Err(err) = AiLog::at(&ctx.root).append(&entry) {
            tracing::warn!("couldn't write the AI-use log: {err}");
        }
    }

    // --------------------------------------------------------------- render

    fn render_header(&mut self, theme: AppTheme, cx: &mut Context<Self>) -> AnyElement {
        let provider = self.provider_label();
        let provider_id = self.provider_id();

        let mut pill = div()
            .id("assistant-provider")
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(999.))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .text_color(theme.text_muted)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(|this, _, _, cx| {
                this.provider_menu_open = !this.provider_menu_open;
                this.menu_open = false;
                cx.notify();
            }));
        if let Some(id) = &provider_id {
            pill = pill.child(provider_badge(id, 14., theme));
        }
        let pill = pill
            .child(provider)
            .child(icon(IconName::ChevronDown, 10., theme.text_muted));

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(14.))
            .pb(px(10.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Assistant"),
            )
            .child(pill)
            .child(
                div()
                    .id("assistant-new-conversation")
                    .w(px(24.))
                    .h(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .tooltip(|window, cx| Tooltip::new("New conversation").build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.new_conversation(cx)))
                    .child(icon(IconName::Plus, 14., theme.text_muted)),
            )
            .child(
                div()
                    .id("assistant-history")
                    .w(px(24.))
                    .h(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .tooltip(|window, cx| Tooltip::new("History").build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.history_open = !this.history_open;
                        this.provider_menu_open = false;
                        this.menu_open = false;
                        this.delete_conversation = None;
                        cx.notify();
                    }))
                    .child(icon(IconName::Clock, 14., theme.text_muted)),
            )
            .child(
                div()
                    .id("assistant-more")
                    .w(px(24.))
                    .h(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = !this.menu_open;
                        this.provider_menu_open = false;
                        cx.notify();
                    }))
                    .child(icon(IconName::Ellipsis, 14., theme.text_muted)),
            )
            .child(
                div()
                    .id("assistant-close")
                    .w(px(24.))
                    .h(px(24.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(AssistantEvent::Close);
                        cx.notify();
                    }))
                    .child(icon(IconName::X, 13., theme.text_muted)),
            );

        header.into_any_element()
    }

    fn render_menus(&mut self, theme: AppTheme, cx: &mut Context<Self>) -> AnyElement {
        let mut layer = div()
            .id("assistant-menu-layer")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.provider_menu_open = false;
                this.menu_open = false;
                cx.notify();
            }));

        if self.provider_menu_open {
            let mut menu = div()
                .id("assistant-provider-menu")
                .absolute()
                .top(px(46.))
                .right(px(44.))
                .w(px(196.))
                .p(px(4.))
                .rounded(px(9.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.elevated_bg)
                .flex()
                .flex_col()
                .gap(px(1.))
                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()));
            let providers: Vec<(String, String)> = self
                .config
                .providers
                .iter()
                .filter(|(_, config)| config.kind.is_text())
                .map(|(id, config)| (id.clone(), config.name.clone()))
                .collect();
            if providers.is_empty() {
                menu = menu.child(
                    div()
                        .px(px(9.))
                        .py(px(6.))
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child("No providers configured"),
                );
            }
            for (index, (id, name)) in providers.into_iter().enumerate() {
                let selected = self.provider_override.as_ref() == Some(&id);
                let badge = provider_badge(&id, 16., theme);
                menu = menu.child(
                    div()
                        .id(("assistant-provider-row", index))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(9.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .text_color(if selected { theme.accent } else { theme.text })
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.hover_bg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.provider_override = Some(id.clone());
                            this.provider_menu_open = false;
                            cx.emit(AssistantEvent::ProviderChanged { id: id.clone() });
                            cx.notify();
                        }))
                        .child(badge)
                        .child(name),
                );
            }
            layer = layer.child(menu);
        }

        if self.menu_open {
            layer = layer.child(
                div()
                    .id("assistant-more-menu")
                    .absolute()
                    .top(px(46.))
                    .right(px(12.))
                    .w(px(190.))
                    .p(px(4.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.elevated_bg)
                    .flex()
                    .flex_col()
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    .child(
                        div()
                            .id("assistant-clear")
                            .px(px(9.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .text_color(theme.text)
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| this.new_conversation(cx)))
                            .child("New conversation"),
                    ),
            );
        }

        layer.into_any_element()
    }

    fn render_history(&mut self, theme: AppTheme, cx: &mut Context<Self>) -> AnyElement {
        let key = self.thread_key();
        let conversations: Vec<(String, i64, String)> = self
            .threads
            .chapters
            .get(&key)
            .map(|list| {
                list.iter()
                    .skip(1)
                    .map(|conversation| {
                        (
                            conversation.id.clone(),
                            conversation.created,
                            conversation.title(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut popover = div()
            .id("assistant-history-popover")
            .absolute()
            .top(px(46.))
            .right(px(12.))
            .w(px(250.))
            .max_h(px(340.))
            .overflow_y_scroll()
            .p(px(6.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
            .flex()
            .flex_col()
            .gap(px(2.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child("EARLIER CONVERSATIONS"),
            );

        if conversations.is_empty() {
            popover = popover.child(
                div()
                    .px(px(6.))
                    .py(px(8.))
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child("No earlier conversations"),
            );
        }

        for (index, (id, created, title)) in conversations.into_iter().enumerate() {
            if self.delete_conversation.as_deref() == Some(id.as_str()) {
                let confirm_id = id.clone();
                popover = popover.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .px(px(6.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(theme.field_bg)
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.text)
                                .child("Delete this conversation?"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .id(("assistant-history-confirm", index))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.danger)
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_conversation_now(confirm_id.clone(), cx)
                                        }))
                                        .child("Delete"),
                                )
                                .child(
                                    div()
                                        .id(("assistant-history-cancel", index))
                                        .text_size(px(11.))
                                        .text_color(theme.text_muted)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.delete_conversation = None;
                                            cx.notify();
                                        }))
                                        .child("Cancel"),
                                ),
                        ),
                );
                continue;
            }

            let open_id = id.clone();
            let delete_id = id.clone();
            let active = self.viewing.as_deref() == Some(id.as_str());
            popover = popover.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .id(("assistant-history-row", index))
                            .flex_1()
                            .min_w_0()
                            .px(px(6.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .text_size(px(11.5))
                            .text_color(if active { theme.accent } else { theme.text })
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.hover_bg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_conversation(open_id.clone(), cx)
                            }))
                            .child(format!("{} · {}", short_date(created), title)),
                    )
                    .child(
                        div()
                            .id(("assistant-history-delete", index))
                            .w(px(20.))
                            .h(px(20.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.hover_bg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_conversation = Some(delete_id.clone());
                                cx.notify();
                            }))
                            .child(icon(IconName::Trash, 12., theme.text_muted)),
                    ),
            );
        }

        div()
            .id("assistant-history-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| {
                this.history_open = false;
                this.delete_conversation = None;
                cx.notify();
            }))
            .child(popover)
            .into_any_element()
    }

    fn render_suggestions(&self, theme: AppTheme, cx: &mut Context<Self>) -> AnyElement {
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        for (index, (label, action)) in SUGGESTIONS.iter().enumerate() {
            let action = action.clone();
            chips = chips.child(
                div()
                    .id(("assistant-suggestion", index))
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(11.5))
                    .text_color(theme.text)
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.send_action(action.clone(), cx)),
                    )
                    .child(*label),
            );
        }
        chips.into_any_element()
    }

    fn render_message(
        &self,
        message_index: usize,
        message: &ThreadMessage,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if message.role == ThreadRole::User {
            return div()
                .flex()
                .justify_end()
                .child(
                    div()
                        .max_w(px(280.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(9.))
                        .bg(theme.accent_soft)
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text)
                        .child(message.text.clone()),
                )
                .into_any_element();
        }

        let mut block = div().flex().flex_col().gap(px(8.));
        for (card_index, card) in message.cards.iter().enumerate() {
            block = block.child(self.render_card(
                message_index,
                card_index,
                card,
                &message.action,
                theme,
                cx,
            ));
        }
        if !self.is_read_only()
            && message
                .cards
                .iter()
                .filter(|card| {
                    card.state == CardState::Open
                        && matches!(card.component, Component::Edit { .. })
                })
                .count()
                >= 2
        {
            block = block.child(
                div()
                    .id(("assistant-accept-all", message_index))
                    .self_end()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .bg(theme.primary_bg)
                    .text_color(theme.primary_text)
                    .text_size(px(11.5))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_all(message_index, window, cx)
                    }))
                    .child("Accept all"),
            );
        }
        block.into_any_element()
    }

    fn card_target(&self, cx: &Context<Self>, entry: &ThreadCard) -> Option<Range<usize>> {
        match &entry.component {
            Component::Edit {
                paragraph,
                original,
                ..
            } => self.resolve(cx, Some(paragraph), original),
            Component::Correction {
                paragraph,
                original,
                ..
            } => self.resolve(cx, Some(paragraph), original),
            Component::Issue {
                paragraph, quote, ..
            } => self.resolve(cx, Some(paragraph), quote),
            Component::Insert { paragraph, .. } => self.resolve(cx, paragraph.as_deref(), ""),
            Component::Questions { paragraph, .. } => self.resolve(cx, paragraph.as_deref(), ""),
            Component::Options {
                paragraph,
                original,
                ..
            } => self.resolve(cx, Some(paragraph), original),
            Component::Text { .. } => None,
        }
    }

    fn render_card(
        &self,
        message: usize,
        card: usize,
        entry: &ThreadCard,
        action_id: &str,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = entry.state;
        let open = state == CardState::Open;
        let read_only = self.is_read_only();

        if !open && !entry.expanded {
            let (status, color) = match state {
                CardState::Applied => ("Applied", theme.success),
                CardState::Rejected => ("Rejected", theme.text_muted),
                CardState::Stale => ("Out of date", theme.danger),
                CardState::Open => ("", theme.text),
            };
            let glyph = if state == CardState::Applied {
                "✓ "
            } else {
                ""
            };
            let name = action_display(action_id)
                .map(str::to_string)
                .unwrap_or_else(|| card_title(&entry.component).to_string());
            let detail = match card_paragraph(&entry.component) {
                Some(paragraph) => format!("{name} ¶{paragraph}"),
                None => name,
            };
            return div()
                .id(("assistant-card-line", message * 100 + card))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(theme.elevated_bg)
                .text_size(px(11.5))
                .text_color(color)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| this.expand_card(message, card, cx)))
                .child(format!("{glyph}{status} · {detail}"))
                .into_any_element();
        }

        let body = match &entry.component {
            Component::Correction {
                original,
                corrected,
                reason,
                ..
            } => div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.danger)
                        .line_through()
                        .child(original.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text)
                        .bg(theme.accent_soft)
                        .child(corrected.clone()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.text_muted)
                        .child(reason.clone()),
                )
                .into_any_element(),
            Component::Text { text } => {
                let text = friendly_none(text.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(19.))
                            .text_color(theme.text)
                            .child(text.clone()),
                    )
                    .child(card_actions(
                        message,
                        card,
                        match entry.link {
                            Some(CardLink::Providers) => {
                                vec![("AI Providers", CardAction::OpenProviders)]
                            }
                            None => vec![("Copy", CardAction::Copy(text))],
                        },
                        theme,
                        cx,
                    ))
                    .into_any_element()
            }
            Component::Edit {
                paragraph,
                original,
                replacement,
                reason,
            } => {
                let stale = self.resolve(cx, Some(paragraph), original).is_none();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(theme.danger)
                            .line_through()
                            .child(original.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(theme.text)
                            .bg(theme.accent_soft)
                            .child(replacement.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.text_muted)
                            .child(reason.clone()),
                    )
                    .child(card_actions(
                        message,
                        card,
                        if !open {
                            vec![("Jump", CardAction::Jump)]
                        } else if read_only {
                            vec![
                                ("From an earlier conversation", CardAction::None),
                                ("Jump", CardAction::Jump),
                            ]
                        } else if stale {
                            vec![
                                ("Jump", CardAction::Jump),
                                ("Out of date", CardAction::None),
                            ]
                        } else {
                            vec![
                                ("Accept", CardAction::AcceptEdit),
                                ("Reject", CardAction::Reject),
                                ("Jump", CardAction::Jump),
                            ]
                        },
                        theme,
                        cx,
                    ))
                    .into_any_element()
            }
            Component::Issue {
                paragraph,
                quote,
                problem,
                fix,
            } => {
                let stale = fix
                    .as_ref()
                    .is_some_and(|fix| self.resolve(cx, Some(paragraph), &fix.original).is_none());
                let mut panel = div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(quote.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(theme.text)
                            .child(problem.clone()),
                    );
                if let Some(fix) = fix {
                    panel = panel.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .p(px(6.))
                            .rounded(px(6.))
                            .bg(theme.field_bg)
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.danger)
                                    .line_through()
                                    .child(fix.original.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text)
                                    .child(fix.replacement.clone()),
                            ),
                    );
                }
                let mut actions = vec![("Jump", CardAction::Jump)];
                if fix.is_some() && open {
                    actions.push(if read_only {
                        ("From an earlier conversation", CardAction::None)
                    } else if stale {
                        ("Out of date", CardAction::None)
                    } else {
                        ("Apply fix", CardAction::AcceptFix)
                    });
                }
                panel
                    .child(card_actions(message, card, actions, theme, cx))
                    .into_any_element()
            }
            Component::Insert { text, .. } => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text)
                        .bg(theme.accent_soft)
                        .child(text.clone()),
                )
                .child(card_actions(
                    message,
                    card,
                    if !open {
                        vec![("Jump", CardAction::Jump)]
                    } else if read_only {
                        vec![
                            ("From an earlier conversation", CardAction::None),
                            ("Jump", CardAction::Jump),
                        ]
                    } else {
                        vec![
                            ("Insert", CardAction::AcceptInsert),
                            ("Jump", CardAction::Jump),
                        ]
                    },
                    theme,
                    cx,
                ))
                .into_any_element(),
            Component::Questions {
                paragraph,
                questions,
            } => {
                let copy = questions.join("\n");
                let mut panel = div().flex().flex_col().gap(px(5.));
                for question in questions {
                    panel = panel.child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(theme.text)
                            .child(format!("• {question}")),
                    );
                }
                let mut actions = vec![("Copy", CardAction::Copy(copy))];
                if paragraph.is_some() {
                    actions.push(("Jump", CardAction::Jump));
                }
                panel
                    .child(card_actions(message, card, actions, theme, cx))
                    .into_any_element()
            }
            Component::Options {
                paragraph,
                original,
                options,
            } => {
                let stale = self.resolve(cx, Some(paragraph), original).is_none();
                let mut panel = div().flex().flex_col().gap(px(6.)).child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(original.clone()),
                );
                for (option_index, option) in options.iter().enumerate() {
                    let mut option_box = div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .p(px(7.))
                        .rounded(px(6.))
                        .bg(theme.field_bg)
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(theme.text)
                                .child(option.clone()),
                        );
                    let link = if !open {
                        None
                    } else if read_only {
                        Some(("From an earlier conversation", false))
                    } else if stale {
                        Some(("Out of date", false))
                    } else {
                        Some(("Use this", true))
                    };
                    if let Some((label, actionable)) = link {
                        let color = if actionable {
                            theme.accent
                        } else {
                            theme.text_faint
                        };
                        let node = div()
                            .id(("assistant-option", option_index))
                            .self_end()
                            .text_size(px(11.))
                            .text_color(color)
                            .child(label);
                        let node = if actionable {
                            node.cursor_pointer().on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.use_option(message, card, option_index, window, cx);
                                    cx.notify();
                                },
                            ))
                        } else {
                            node
                        };
                        option_box = option_box.child(node);
                    }
                    panel = panel.child(option_box);
                }
                if open && !read_only {
                    panel = panel.child(card_actions(
                        message,
                        card,
                        vec![("Reject", CardAction::Reject)],
                        theme,
                        cx,
                    ));
                }
                panel.into_any_element()
            }
        };

        let mut outer = div()
            .id(("assistant-card", message * 100 + card))
            .flex()
            .flex_col()
            .gap(px(9.))
            .p(px(11.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg);
        if let Some(range) = self.card_target(cx, entry) {
            let color = theme.accent_soft;
            outer = outer.on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                let decorations = if *hovered {
                    vec![Decoration {
                        range: range.clone(),
                        kind: DecorationKind::Highlight(color),
                    }]
                } else {
                    Vec::new()
                };
                this.editor
                    .update(cx, |editor, cx| editor.set_highlights(decorations, cx));
            }));
        }
        outer
            .child(
                div()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child(card_title(&entry.component)),
            )
            .child(body)
            .into_any_element()
    }

    fn render_composer(
        &mut self,
        theme: AppTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (selection, has_selection) = if self.ignore_selection {
            (0..0, false)
        } else if let Some((range, _)) = &self.captured_selection {
            (range.clone(), !range.is_empty())
        } else {
            let range = self.editor.read(cx).selected_range();
            let has = !range.is_empty();
            (range, has)
        };
        let context_label = if has_selection {
            let paragraph = self.editor.read(cx).doc().block_index_at(selection.start) + 1;
            format!("Selection · ¶{paragraph}")
        } else {
            "Whole chapter".to_string()
        };
        let details = if has_selection {
            "Sends: outline, chapter synopsis, the selected passage."
        } else {
            "Sends: outline, chapter synopsis, the whole chapter."
        };

        let mut context_chip = div()
            .id("assistant-context")
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(999.))
            .border_1()
            .border_color(theme.border)
            .text_size(px(10.5))
            .text_color(theme.text_muted)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.context_hover != *hovered {
                    this.context_hover = *hovered;
                    cx.notify();
                }
            }))
            .child(if has_selection {
                icon(IconName::TextCursorInput, 11., theme.text_muted)
            } else {
                icon(IconName::BookOpen, 11., theme.text_muted)
            })
            .child(context_label);
        if has_selection {
            context_chip = context_chip.child(
                div()
                    .id("assistant-context-clear")
                    .w(px(14.))
                    .h(px(14.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ignore_selection = true;
                        this.captured_selection = None;
                        cx.notify();
                    }))
                    .child(icon(IconName::X, 9., theme.text_muted)),
            );
        }

        let mut composer = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(div().flex().items_center().gap(px(6.)).child(context_chip));

        if self.context_hover {
            composer = composer.child(
                div()
                    .absolute()
                    .bottom(px(92.))
                    .left(px(0.))
                    .w(px(300.))
                    .p(px(9.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.elevated_bg)
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(details),
            );
        }

        let has_text = !self.input.read(cx).text().to_string().trim().is_empty();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        if focused && !has_text && !self.messages().is_empty() {
            composer = composer.child(self.render_suggestions(theme, cx));
        }

        let mut field = div()
            .flex()
            .items_end()
            .gap(px(6.))
            .p(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.field_bg)
            .child(
                div().flex_1().min_w_0().child(
                    Textarea::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(12.5)),
                ),
            );

        let button = div()
            .id("assistant-send")
            .w(px(26.))
            .h(px(26.))
            .rounded(px(13.))
            .bg(theme.accent)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                if this.running {
                    this.stop(cx);
                } else {
                    this.send_message(cx);
                }
            }))
            .child(if self.running {
                icon(IconName::CircleStop, 13., theme.on_accent)
            } else {
                icon(IconName::ArrowUp, 13., theme.on_accent)
            });
        field = field.child(button);
        composer = composer.child(field);
        composer.into_any_element()
    }
}

const SUGGESTIONS: [(&str, Action); 4] = [
    ("Ask me questions", Action::AskQuestions),
    ("Check for missing sources", Action::Cite),
    ("Check the argument", Action::CheckArgument),
    ("Write short-form hooks", Action::ShortForm),
];

#[derive(Clone)]
enum CardAction {
    AcceptEdit,
    AcceptFix,
    AcceptInsert,
    Reject,
    Jump,
    Copy(String),
    OpenProviders,
    None,
}

fn card_actions(
    message: usize,
    card: usize,
    actions: Vec<(&'static str, CardAction)>,
    theme: AppTheme,
    cx: &mut Context<AssistantPanel>,
) -> AnyElement {
    let mut row = div().flex().flex_wrap().items_center().gap(px(8.));
    for (index, (label, action)) in actions.into_iter().enumerate() {
        let id = ("assistant-card-action", message * 100 + card * 10 + index);
        let node = div()
            .id(id)
            .text_size(px(11.))
            .text_color(match action {
                CardAction::None => theme.text_faint,
                CardAction::Reject => theme.text_muted,
                _ => theme.accent,
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                match &action {
                    CardAction::AcceptEdit => this.apply_edit(message, card, window, cx),
                    CardAction::AcceptFix => this.apply_fix(message, card, window, cx),
                    CardAction::AcceptInsert => this.apply_insert(message, card, window, cx),
                    CardAction::Reject => this.reject_card(message, card, cx),
                    CardAction::Jump => this.jump_to(message, card, cx),
                    CardAction::Copy(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    }
                    CardAction::OpenProviders => cx.emit(AssistantEvent::OpenProviders),
                    CardAction::None => {}
                }
                cx.notify();
            }))
            .child(label);
        row = row.child(node);
    }
    row.into_any_element()
}

fn card_title(component: &Component) -> Cow<'static, str> {
    match component {
        Component::Text { .. } => Cow::Borrowed("ANSWER"),
        Component::Edit { .. } => Cow::Borrowed("EDIT"),
        Component::Correction { .. } => Cow::Borrowed("CORRECTION"),
        Component::Insert { .. } => Cow::Borrowed("INSERT"),
        Component::Issue { .. } => Cow::Borrowed("ISSUE"),
        Component::Questions { .. } => Cow::Borrowed("QUESTIONS"),
        Component::Options { .. } => Cow::Borrowed("OPTIONS"),
    }
}

fn card_paragraph(component: &Component) -> Option<usize> {
    let paragraph = match component {
        Component::Edit { paragraph, .. }
        | Component::Correction { paragraph, .. }
        | Component::Issue { paragraph, .. }
        | Component::Options { paragraph, .. } => Some(paragraph.as_str()),
        Component::Insert { paragraph, .. } => paragraph.as_deref(),
        Component::Questions { paragraph, .. } => paragraph.as_deref(),
        Component::Text { .. } => None,
    }?;
    paragraph.trim().strip_prefix('p')?.parse().ok()
}

/// Turns one model correction into a byte range, rejecting anything that is
/// not inside the paragraph text it was given or that would touch a tag.
fn resolve_correction(
    units: &[crate::proofread::ChunkUnit],
    fix: CorrectionItem,
) -> Option<ProofreadCorrection> {
    let raw = fix.paragraph.trim().trim_matches(['[', ']']);
    let raw = raw.strip_prefix('p').unwrap_or(raw);
    let paragraph = raw.parse::<usize>().ok()?.checked_sub(1)?;
    let unit = units.iter().find(|unit| unit.paragraph == paragraph)?;
    if fix.original.trim().is_empty()
        || fix.original == fix.corrected
        || fix.original.contains('\n')
        || fix.corrected.contains('\n')
    {
        return None;
    }
    let start = unit.text.find(&fix.original)?;
    let local = start..start + fix.original.len();
    if proofread::touches_tag(&unit.text, local.clone()) {
        return None;
    }
    Some(ProofreadCorrection {
        paragraph,
        range: unit.doc_start + local.start..unit.doc_start + local.end,
        original: fix.original,
        corrected: fix.corrected,
        reason: fix.reason,
        status: CorrectionStatus::Pending,
    })
}

fn action_display(id: &str) -> Option<&'static str> {
    match id {
        "tighten" => Some("Tighten"),
        "proofread" => Some("Proofread"),
        "clarify" => Some("Clarify"),
        "expand" => Some("Expand"),
        "ask_questions" => Some("Ask me questions"),
        "cite" => Some("Check for missing sources"),
        "check_argument" => Some("Check the argument"),
        "dialogue" => Some("Polish dialogue"),
        "continuity" => Some("Check continuity"),
        "pacing" => Some("Check pacing"),
        "meter" => Some("Meter"),
        "sound" => Some("Sound"),
        "sequence" => Some("Sequence"),
        "short_form" => Some("Write short-form hooks"),
        _ => None,
    }
}

fn short_date(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|date| date.format("%-d %b").to_string())
        .unwrap_or_default()
}

fn action_label(action: &Action) -> String {
    match action {
        Action::Proofread => "Proofread".into(),
        Action::AskQuestions => "Ask me questions".into(),
        Action::Cite => "Check for missing sources".into(),
        Action::CheckArgument => "Check the argument".into(),
        Action::ShortForm => "Write short-form hooks".into(),
        Action::Tighten => "Tighten".into(),
        Action::Clarify => "Clarify".into(),
        Action::Expand => "Expand".into(),
        Action::Dialogue => "Polish dialogue".into(),
        Action::Continuity => "Check continuity".into(),
        Action::Pacing => "Check pacing".into(),
        Action::Meter => "Meter".into(),
        Action::Sound => "Sound".into(),
        Action::Sequence => "Sequence".into(),
        Action::Chat(text) => text.clone(),
    }
}

fn normalize_component(component: Component) -> Component {
    match component {
        Component::Text { text } => Component::Text {
            text: friendly_none(text),
        },
        other => other,
    }
}

fn friendly_none(text: String) -> String {
    let normalized = text.trim().trim_end_matches('.').to_lowercase();
    if matches!(
        normalized.as_str(),
        "none" | "no issues" | "nothing" | "no conflicts" | "no problems"
    ) {
        "Looks good, nothing to flag.".to_string()
    } else {
        text
    }
}

fn clean_plain(raw: &str) -> String {
    let mut text = raw.trim();
    for fence in ["```json", "```"] {
        text = text.strip_prefix(fence).unwrap_or(text).trim();
    }
    text.strip_suffix("```").unwrap_or(text).trim().to_string()
}

impl Render for AssistantPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_thread();
        if self.clear_input {
            self.clear_input = false;
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        let selection = self.editor.read(cx).selected_range();
        if selection != self.last_selection {
            self.last_selection = selection.clone();
            self.ignore_selection = false;
            if !selection.is_empty()
                && self
                    .captured_selection
                    .as_ref()
                    .is_some_and(|(range, _)| range != &selection)
            {
                self.captured_selection = None;
            }
        }
        let theme = *cx.global::<AppTheme>();
        let messages = self.messages().to_vec();

        let mut body = div()
            .id("assistant-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.));

        if messages.is_empty() {
            body = body
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_muted)
                        .child("Ask about this chapter, or try:"),
                )
                .child(self.render_suggestions(theme, cx));
        } else {
            for (index, message) in messages.iter().enumerate() {
                body = body.child(self.render_message(index, message, theme, cx));
            }
            if self.running {
                body = body.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child("Thinking…"),
                );
            }
        }

        let mut panel = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.panel_bg)
            .text_color(theme.text)
            .font_family(theme.ui_font())
            .child(self.render_header(theme, cx));

        if self.viewing.is_some() {
            panel = panel.child(
                div()
                    .mx(px(16.))
                    .mb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(theme.field_bg)
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child("Viewing an earlier conversation."),
                    )
                    .child(
                        div()
                            .id("assistant-back-current")
                            .text_size(px(11.5))
                            .text_color(theme.accent)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.back_to_current(cx)))
                            .child("Back to current"),
                    ),
            );
        }

        if let Some(error) = self.error.clone() {
            panel = panel.child(
                div()
                    .mx(px(16.))
                    .mb(px(6.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.danger)
                    .bg(theme.field_bg)
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(theme.danger)
                    .child(error),
            );
        }

        panel = panel.child(body);
        if !self.is_read_only() {
            panel = panel.child(
                div()
                    .px(px(16.))
                    .pb(px(14.))
                    .pt(px(8.))
                    .child(self.render_composer(theme, window, cx)),
            );
        }
        if self.provider_menu_open || self.menu_open {
            panel = panel.child(self.render_menus(theme, cx));
        }
        if self.history_open {
            panel = panel.child(self.render_history(theme, cx));
        }
        panel
    }
}
