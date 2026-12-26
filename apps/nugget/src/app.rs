//! The application shell: routes between screens, owns the open project,
//! saves it, and hosts the chapter editor and assistant entities.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, Image,
    ImageFormat, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Pixels, Point,
    Render, SharedString, Styled, Subscription, Task, Window, WindowAppearance, div, point, px,
};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectGroup, SelectState};
use gpui_kit::component::{IndexPath, Theme as ComponentTheme, ThemeMode};
use nugget_ai::prompts::ProofreadRules;
use nugget_ai::providers::{image_provider, text_provider};
use nugget_ai::{
    AiConfig, AiEvent, AiRuntime, ImageEvent, ImageRequest, ModelRole, ProviderConfig,
    ProviderKind, RequestHandle,
};
use nugget_core::{
    AiLog, AiLogEntry, CatalogueFont, Codex, CodexEntry, CodexKind, CreateOptions, IdeaBoard,
    IdeaEntry, Node, NodeKind, Project, Snapshots, Status, Template, Ulid, WordLog,
};
use nugget_doc::{ChapterDoc, Spelling, TagExportMode, convert};
use nugget_editor::{
    ChapterEditor, Decoration, DecorationKind, EditorEvent, EditorStyle, EditorToolbar,
    EditorToolbarEvent, InputRules, InsertKind, PageNumbers, ReferenceKind,
};
use nugget_export::{Format as ExportFormat, export_project};
use nugget_platform::{KeychainStore, SecretStore, SpellChecker};
use nugget_research::{Author, Library, Source};

use crate::assistant::{AssistContext, AssistantEvent, AssistantPanel};
use crate::cover::{
    AuthorPosition, BarcodeChoice, CoverArt, CoverDesign, CoverMode, CoverRecord, CoverStyle,
    CoverView, HISTORY_LIMIT, SpineDirection, TitlePosition,
};
use crate::keys::KeysPanel;
use crate::proofread::{CorrectionStatus, ProofreadCorrection, locate as locate_proofread};
use crate::recent::{self, RecentProject};
use crate::routes::{CenterTab, Route, SettingsSection};
use crate::settings::{
    AppSettings, AppearanceMode, FontKind, Language, ModelOption, PreferredList, PreferredModel,
    SyncTarget, TITLE_FONTS, ThemeName, Typography, font_family, provider_models,
};
use crate::theme::AppTheme;
use crate::util;
use crate::views;
use crate::{
    AiActions, Dismiss, ExportAll, NewBook, NewConversation, NewSection, OpenKeys, OpenProject,
    Save, TakeSnapshot, ToggleAssistant, ToggleDark,
};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(800);

/// How long typing must pause before the print-page count is refreshed.
const PAGINATION_DELAY: Duration = Duration::from_secs(2);

/// How long transient cover-action messages stay visible.
const COVER_STATUS_TIMEOUT: Duration = Duration::from_secs(5);

/// The selection the context menu was opened on, captured so the action still
/// sees it if focus moves to the menu or the sidebar.
#[derive(Clone)]
pub(crate) struct SelectionCapture {
    pub range: Range<usize>,
    pub text: String,
}

/// An open ellipsis/context menu. `node` is `None` for the binder header,
/// which only offers "New part" and "New chapter". `allow_add` is off for
/// corkboard cards, whose menu only edits the card.
#[derive(Clone, Copy)]
pub(crate) struct ContextMenu {
    pub node: Option<Ulid>,
    pub position: Point<Pixels>,
    pub allow_add: bool,
}

/// The open font dropdown on the Settings screen.
#[derive(Clone, Copy)]
pub(crate) struct FontMenu {
    pub kind: FontKind,
    pub anchor: Bounds<Pixels>,
}

/// The "More fonts…" modal.
pub(crate) struct FontsModal {
    pub kind: FontKind,
    pub downloading: Option<String>,
    pub errors: std::collections::BTreeMap<String, String>,
}

/// One saved cover image with the prompt and model that produced it.
#[derive(Clone)]
pub(crate) struct HistoryArt {
    pub art: CoverArt,
    pub file: String,
    pub prompt: String,
    pub style: CoverStyle,
    pub model: String,
    pub created: i64,
    pub ai: bool,
}

impl HistoryArt {
    fn record(&self) -> CoverRecord {
        CoverRecord {
            file: self.file.clone(),
            prompt: self.prompt.clone(),
            style: Some(self.style),
            model: self.model.clone(),
            created: self.created,
            ai: self.ai,
        }
    }
}

/// Four-state result for one print check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckState {
    Passed,
    Warning,
    Info,
    NotApplicable,
}

#[derive(Clone, Debug)]
pub(crate) struct CoverCheck {
    pub state: CheckState,
    pub message: String,
}

#[derive(Clone, Debug)]
pub(crate) struct CoverChecks {
    pub safe: CoverCheck,
    pub barcode: CoverCheck,
    pub spine: CoverCheck,
    pub artwork: CoverCheck,
    pub title: CoverCheck,
    pub blurb: CoverCheck,
    pub contrast: CoverCheck,
    pub files: CoverCheck,
}

/// Which note editor is open, and whether it is editing an existing entry.
#[derive(Clone, Copy)]
pub(crate) enum NoteDialog {
    Research { id: Option<Ulid> },
    Idea { id: Option<Ulid> },
    Codex { id: Option<Ulid>, kind: CodexKind },
}

/// A research, idea or codex entry awaiting delete confirmation.
#[derive(Clone, Copy)]
pub(crate) enum NoteTarget {
    Research(Ulid),
    Idea(Ulid),
    Codex(Ulid),
}

/// An open insert popover, anchored to the toolbar button that opened it.
#[derive(Clone)]
pub(crate) struct InsertPicker {
    pub kind: InsertKind,
    pub at: Point<Pixels>,
    /// The editor selection captured when the picker opened. Inserts use this
    /// even if focus or the selection changes while the popover is open.
    pub range: std::ops::Range<usize>,
}

/// The range a picker insert must use: the one captured at open time, not the
/// editor's current selection.
fn picker_insert_range(
    picker: Option<&InsertPicker>,
    current: std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    picker.map(|picker| picker.range.clone()).unwrap_or(current)
}

/// The next pending correction at or after `from`, wrapping around.
fn next_pending(corrections: &[ProofreadCorrection], from: usize) -> Option<usize> {
    let len = corrections.len();
    if len == 0 {
        return None;
    }
    (1..=len).find_map(|step| {
        let index = (from + step) % len;
        corrections[index].status.is_pending().then_some(index)
    })
}

/// A codex or citation reference under the pointer, shown as a hover card at
/// the pointer position.
#[derive(Clone)]
pub(crate) struct ReferenceHover {
    pub kind: ReferenceKind,
    /// The ULID stored in the reference mark, as text.
    pub id: String,
    pub at: Point<Pixels>,
}

/// The expression tag under the pointer, shown with its provider renderings.
#[derive(Clone)]
pub(crate) struct TagHover {
    pub tag: String,
    pub at: Point<Pixels>,
}

/// The open "Go to page" popover, anchored where the indicator was clicked.
#[derive(Clone)]
pub(crate) struct GoToPage {
    pub at: Point<Pixels>,
}

/// A rewrite waiting for the author beside the selection.
#[derive(Clone)]
pub(crate) struct InlineReview {
    pub range: Range<usize>,
    pub original: String,
    pub replacement: String,
    pub reason: String,
    pub running: bool,
    pub error: Option<SharedString>,
    pub action: String,
    pub provider: String,
    pub model: String,
    pub chars_sent: usize,
    pub chars_received: usize,
}

/// One proofreading run: the corrections it found and where the author is.
#[derive(Clone)]
pub(crate) struct ProofreadSession {
    pub corrections: Vec<ProofreadCorrection>,
    pub active: Option<usize>,
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub error: Option<SharedString>,
    /// "No corrections needed", when the model found nothing.
    pub message: Option<SharedString>,
    pub provider: String,
    pub model: String,
    pub chars_sent: usize,
    pub chars_received: usize,
}

impl ProofreadSession {
    pub(crate) fn pending(&self) -> usize {
        self.corrections
            .iter()
            .filter(|correction| correction.status.is_pending())
            .count()
    }

    pub(crate) fn stale(&self) -> usize {
        self.corrections
            .iter()
            .filter(|correction| correction.status == CorrectionStatus::Stale)
            .count()
    }
}

pub(crate) struct NewNode {
    pub kind: NodeKind,
    parent: Option<Ulid>,
    index: Option<usize>,
}

pub struct NuggetApp {
    pub(crate) route: Route,
    pub(crate) settings_section: SettingsSection,
    pub(crate) dark: bool,
    pub(crate) theme: AppTheme,
    /// When the Welcome mark began its one-shot assemble animation. `None`
    /// means it is shown still.
    pub(crate) welcome_mark_start: Option<Instant>,
    pub(crate) project: Option<Project>,
    pub(crate) current: Option<Ulid>,
    pub(crate) editor: Entity<ChapterEditor>,
    pub(crate) assistant: Entity<AssistantPanel>,
    pub(crate) keys: Entity<KeysPanel>,
    pub(crate) ai_config: AiConfig,
    pub(crate) context: Rc<RefCell<AssistContext>>,
    pub(crate) status: SharedString,
    pub(crate) notice: Option<SharedString>,
    pub(crate) recents: Vec<RecentProject>,
    pub(crate) settings: AppSettings,
    pub(crate) save_task: Option<Task<()>>,
    /// Cached print pagination shared by the status bar and the cover studio.
    pub(crate) pagination: Option<Rc<nugget_export::ManuscriptPagination>>,
    pub(crate) pagination_counting: bool,
    pub(crate) pagination_key: u64,
    pub(crate) pagination_token: u64,
    pub(crate) pagination_task: Option<Task<()>>,
    pub(crate) pagination_debounce: Option<Task<()>>,
    pub(crate) open_task: Option<Task<()>>,
    pub(crate) export_task: Option<Task<()>>,
    pub(crate) export_open: bool,
    pub(crate) export_format: ExportFormat,
    pub(crate) export_busy: bool,
    pub(crate) export_note: Option<SharedString>,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) _subscriptions: Vec<Subscription>,
    pub(crate) focus_mode: bool,
    pub(crate) inspector_visible: bool,
    pub(crate) center_tab: CenterTab,
    pub(crate) codex_kind: CodexKind,
    pub(crate) snapshot_label: String,
    pub(crate) snapshot_count: usize,
    pub(crate) word_log: WordLog,
    pub(crate) progress_open: bool,
    pub(crate) research: Library,
    pub(crate) ideas: IdeaBoard,
    pub(crate) codex: Codex,
    pub(crate) note_dialog: Option<NoteDialog>,
    pub(crate) note_delete: Option<NoteTarget>,
    pub(crate) note_title_input: Entity<InputState>,
    pub(crate) note_author_input: Entity<InputState>,
    pub(crate) note_url_input: Entity<InputState>,
    pub(crate) note_idea_editor: Entity<ChapterEditor>,
    pub(crate) note_idea_toolbar: Entity<EditorToolbar>,
    pub(crate) editor_toolbar: Entity<EditorToolbar>,
    pub(crate) insert_picker: Option<InsertPicker>,
    pub(crate) insert_picker_search: Entity<InputState>,
    /// The codex or citation under the pointer, shown as a hover card.
    pub(crate) reference_hover: Option<ReferenceHover>,
    /// The expression tag under the pointer, shown as a hover card.
    pub(crate) tag_hover: Option<TagHover>,
    /// The open "Go to page" popover.
    pub(crate) go_to_page: Option<GoToPage>,
    pub(crate) page_input: Entity<InputState>,
    /// A short "Tags changed" note after an AI edit could not restore a tag.
    pub(crate) tags_note: Option<SharedString>,
    pub(crate) note_name_input: Entity<InputState>,
    pub(crate) note_aliases_input: Entity<InputState>,
    pub(crate) note_description_input: Entity<TextareaState>,
    /// Picture chosen in the codex dialog, before the entry is saved.
    pub(crate) note_image: Option<String>,
    pub(crate) ai_today: usize,
    pub(crate) loading_doc: bool,
    pub(crate) new_title_input: Entity<InputState>,
    pub(crate) new_author_input: Entity<InputState>,
    pub(crate) new_target_input: Entity<InputState>,
    pub(crate) new_template: String,
    pub(crate) new_use_parts: bool,
    /// Front, back and generated pages ticked on the New book screen.
    pub(crate) new_matter: nugget_core::MatterChoice,
    /// Whether the author changed the ticks since picking the template.
    pub(crate) new_matter_edited: bool,
    /// Ticks changed on other templates, kept while switching cards.
    pub(crate) new_matter_by_template: std::collections::HashMap<String, nugget_core::MatterChoice>,
    /// The Pages chips are open.
    pub(crate) new_pages_open: bool,
    /// Script format on the New project screen (screenplay or audio and video).
    pub(crate) new_format: String,
    pub(crate) context_menu: Option<ContextMenu>,
    /// Where the View menu is anchored while open.
    pub(crate) view_menu: Option<Point<Pixels>>,
    /// Where the Format menu is anchored while open.
    pub(crate) format_menu: Option<Point<Pixels>>,
    pub(crate) selection_capture: Option<SelectionCapture>,
    pub(crate) selection_menu: Option<Point<Pixels>>,
    pub(crate) inline_review: Option<InlineReview>,
    /// The current proofreading run, if any.
    pub(crate) proofread: Option<ProofreadSession>,
    pub(crate) book_menu_open: bool,
    pub(crate) book_details_open: bool,
    pub(crate) book_details_title_input: Entity<InputState>,
    pub(crate) book_details_tab: crate::book_details::DetailsTab,
    /// The "Add front or back matter" picker.
    pub(crate) matter_picker_open: bool,
    pub(crate) publishing_form: crate::book_details::PublishingForm,
    pub(crate) book_details_author_input: Entity<InputState>,
    pub(crate) book_details_target_input: Entity<InputState>,
    /// The spelling choice staged in the book-details dialog.
    pub(crate) book_details_spelling: Spelling,
    pub(crate) delete_book_open: bool,
    pub(crate) book_options: Vec<RecentProject>,
    pub(crate) book_search_input: Entity<InputState>,
    pub(crate) new_node: Option<NewNode>,
    pub(crate) rename_target: Option<Ulid>,
    pub(crate) rename_input: Entity<InputState>,
    /// The node whose synopsis is being edited.
    pub(crate) synopsis_target: Option<Ulid>,
    pub(crate) synopsis_input: Entity<TextareaState>,
    pub(crate) delete_target: Option<Ulid>,
    pub(crate) search_input: Entity<InputState>,
    pub(crate) font_menu: Option<FontMenu>,
    pub(crate) font_search_input: Entity<InputState>,
    pub(crate) fonts_modal: Option<FontsModal>,
    pub(crate) fonts_modal_search: Entity<InputState>,
    pub(crate) fonts_modal_token: u64,
    pub(crate) fonts_catalogue: Option<Vec<CatalogueFont>>,
    pub(crate) fonts_catalogue_loading: bool,
    pub(crate) fonts_catalogue_unavailable: bool,
    pub(crate) fonts_catalogue_task: Option<Task<()>>,
    pub(crate) font_download_task: Option<Task<()>>,
    pub(crate) theme_select: Entity<SelectState<Vec<&'static str>>>,
    pub(crate) language_select: Entity<SelectState<Vec<&'static str>>>,
    pub(crate) runtime: Rc<AiRuntime>,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) cover_prompt: Entity<TextareaState>,
    pub(crate) cover_author_input: Entity<InputState>,
    pub(crate) cover_subtitle_input: Entity<InputState>,
    pub(crate) cover_headline_input: Entity<InputState>,
    pub(crate) cover_blurb_input: Entity<TextareaState>,
    pub(crate) cover_bio_input: Entity<TextareaState>,
    pub(crate) cover_publisher_input: Entity<InputState>,
    pub(crate) cover_font_select: Entity<SelectState<Vec<String>>>,
    pub(crate) cover_model_select: Entity<SelectState<Vec<ModelOption>>>,
    /// Preferred provider (and model) per role, shown in AI Providers settings.
    pub(crate) text_model_select: Entity<SelectState<PreferredList>>,
    pub(crate) image_model_select: Entity<SelectState<PreferredList>>,
    pub(crate) voice_model_select: Entity<SelectState<PreferredList>>,
    pub(crate) cover_design: CoverDesign,
    pub(crate) cover_art: Option<CoverArt>,
    pub(crate) cover_own_front: Option<CoverArt>,
    pub(crate) cover_own_spine: Option<CoverArt>,
    pub(crate) cover_own_back: Option<CoverArt>,
    pub(crate) cover_history: Vec<HistoryArt>,
    pub(crate) cover_variations: Vec<HistoryArt>,
    pub(crate) cover_latest: Vec<HistoryArt>,
    pub(crate) cover_art_ai: bool,
    pub(crate) cover_selected: usize,
    pub(crate) cover_generating: bool,
    pub(crate) cover_status: String,
    /// Status shown directly under the "Suggest prompts" action.
    pub(crate) cover_prompt_status: String,
    /// Bumped whenever the prompt status changes, so a stale timer cannot
    /// clear a newer message.
    pub(crate) cover_prompt_status_token: u64,
    /// Status shown directly under the "Draft from synopsis" action.
    pub(crate) cover_draft_status: String,
    pub(crate) cover_draft_status_token: u64,
    pub(crate) cover_task: Option<Task<()>>,
    pub(crate) cover_handle: Option<RequestHandle>,
    pub(crate) cover_pages: u32,
    pub(crate) cover_pages_counting: bool,
    pub(crate) cover_barcode_art: Option<CoverArt>,
    pub(crate) cover_photo_art: Option<CoverArt>,
    pub(crate) cover_prompt_suggestions: Vec<String>,
    pub(crate) cover_prompt_running: bool,
    pub(crate) cover_prompt_task: Option<Task<()>>,
    pub(crate) cover_draft_running: bool,
    pub(crate) cover_draft_task: Option<Task<()>>,
    pub(crate) cover_blurb_ai: bool,
    pub(crate) cover_show_history: bool,
    pub(crate) cover_preview: Option<Arc<Image>>,
    /// The previously rendered preview, drawn underneath the current one so a
    /// freshly replaced SVG never shows a blank frame while it decodes.
    pub(crate) cover_preview_prev: Option<Arc<Image>>,
    /// Cached artwork sampling, keyed by image and layout inputs.
    pub(crate) cover_art_analysis: Option<nugget_export::ArtworkAnalysis>,
    pub(crate) cover_art_analysis_key: String,
    pub(crate) cover_preview_dims: (f32, f32, f32),
    pub(crate) cover_measurements: Option<nugget_export::CoverMeasurements>,
    pub(crate) cover_preview_key: String,
    pub(crate) cover_preview_token: u64,
    pub(crate) cover_preview_task: Option<Task<()>>,
    /// The app-wide audio player (read aloud, narration, previews).
    pub(crate) player: nugget_audio::AudioPlayer,
    /// The reading in progress, if any.
    pub(crate) reading: Option<crate::narration::ReadSession>,
    pub(crate) reading_serial: u64,
    pub(crate) reading_ticker: Option<Task<()>>,
    pub(crate) ticker_alive: bool,
    /// The cost confirmation shown before new voice audio is generated.
    pub(crate) voice_confirm: Option<crate::narration::VoiceConfirm>,
    /// The record / upload / sync dialog.
    pub(crate) narration_panel: Option<crate::narration::NarrationPanel>,
    pub(crate) voice_list: crate::narration::VoiceList,
    pub(crate) local_downloads:
        HashMap<crate::settings::SpeechEngine, Arc<std::sync::atomic::AtomicU64>>,
    pub(crate) local_errors: HashMap<crate::settings::SpeechEngine, String>,
    pub(crate) voice_preview_task: Option<Task<()>>,
    /// Scroll position of the poem Read aloud view, and the line it last
    /// scrolled to.
    pub(crate) read_aloud_scroll: gpui::ScrollHandle,
    pub(crate) read_aloud_followed: Option<usize>,
}

impl Focusable for NuggetApp {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl NuggetApp {
    pub fn new(project: Option<Project>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = AppSettings::load();
        let dark = settings.appearance.is_dark(is_dark(cx.window_appearance()));
        let welcome_mark_start = project.is_none().then(Instant::now);
        let theme = AppTheme::resolve(settings.theme, dark);
        cx.set_global(theme);
        ComponentTheme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );

        let editor_style =
            theme.editor_style_with(font_family(&settings.typography.body), theme.mono_font());
        let editor = cx.new(|cx| {
            let mut editor = ChapterEditor::new(ChapterDoc::default(), cx);
            editor.set_style(editor_style.clone(), cx);
            let checker: Rc<dyn SpellChecker> = Rc::from(nugget_platform::system_spell_checker());
            editor.set_spell_checker(Some(checker), cx);
            editor
        });
        let note_idea_editor = cx.new(|cx| {
            let mut editor = ChapterEditor::new(ChapterDoc::default(), cx);
            editor.set_style(editor_style, cx);
            let checker: Rc<dyn SpellChecker> = Rc::from(nugget_platform::system_spell_checker());
            editor.set_spell_checker(Some(checker), cx);
            editor
        });
        let note_idea_toolbar =
            cx.new(|cx| EditorToolbar::new(note_idea_editor.clone(), window, cx));
        let editor_toolbar = cx.new(|cx| EditorToolbar::new(editor.clone(), window, cx));

        let secrets: Arc<dyn SecretStore> = Arc::new(KeychainStore);
        let runtime = Rc::new(AiRuntime::new().expect("start AI runtime"));
        let context = Rc::new(RefCell::new(AssistContext::default()));
        let config = crate::paths::load_ai_config();
        let assistant = cx.new(|cx| {
            AssistantPanel::new(
                editor.clone(),
                context.clone(),
                runtime.clone(),
                config.clone(),
                secrets.clone(),
                true,
                window,
                cx,
            )
        });
        let assistant_sub = cx.subscribe(
            &assistant,
            |this: &mut Self, _, event: &AssistantEvent, cx| {
                this.handle_assistant_event(event.clone(), cx);
            },
        );
        if let Some(id) = settings.ai_text_provider.clone() {
            assistant.update(cx, |panel, cx| panel.set_provider_override(Some(id), cx));
        }
        let new_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("The book's title"));
        let new_author_input = cx.new(|cx| InputState::new(window, cx).placeholder("Pen name"));
        let new_target_input = cx.new(|cx| InputState::new(window, cx).placeholder("Target words"));
        let rename_input = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let synopsis_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("A sentence or two about this chapter")
                .auto_grow(3, 8)
        });
        let book_details_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Book title"));
        let publishing_form = crate::book_details::PublishingForm::new(window, cx);
        let book_details_author_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Author or pen name"));
        let book_details_target_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Target words"));
        let book_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search books..."));
        let page_input = cx.new(|cx| InputState::new(window, cx).placeholder("Page number"));
        let cover_prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Describe the mood, imagery and colours")
                .auto_grow(4, 8)
        });
        let cover_author_input = cx.new(|cx| InputState::new(window, cx).placeholder("Pen name"));
        let cover_subtitle_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Subtitle (optional)"));
        let cover_headline_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("A one-line hook (optional)"));
        let cover_blurb_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("What the book is about, in a few sentences")
                .auto_grow(4, 8)
        });
        let cover_bio_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("One or two sentences about you")
                .auto_grow(2, 5)
        });
        let cover_publisher_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. your imprint"));
        let cover_font_items: Vec<String> =
            TITLE_FONTS.iter().map(|font| font.to_string()).collect();
        let cover_font_select = cx.new(|cx| {
            SelectState::new(cover_font_items, Some(IndexPath::new(0)), window, cx).searchable(true)
        });
        let cover_models: Vec<(String, String)> = config
            .providers
            .iter()
            .filter(|(_, provider)| matches!(provider.kind, ProviderKind::OpenAiImages))
            .map(|(id, provider)| (id.clone(), provider.name.clone()))
            .collect();
        let cover_default_model = cover_models
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        let cover_model_index = cover_models
            .iter()
            .position(|(id, _)| *id == cover_default_model);
        let cover_model_items: Vec<ModelOption> = cover_models
            .iter()
            .map(|(id, name)| ModelOption {
                id: id.clone(),
                name: name.clone(),
                provider_id: id.clone(),
            })
            .collect();
        let cover_model_select = cx.new(|cx| {
            SelectState::new(
                cover_model_items,
                cover_model_index.map(IndexPath::new),
                window,
                cx,
            )
            .searchable(true)
        });
        let (text_pref_items, text_pref_index) = preferred_model_groups(
            &config,
            ModelRole::Text,
            settings.ai_text_provider.as_deref(),
        );
        let text_model_select = cx.new(|cx| {
            SelectState::new(text_pref_items, text_pref_index, window, cx).searchable(true)
        });
        let (image_pref_items, image_pref_index) = preferred_model_groups(
            &config,
            ModelRole::Image,
            settings.ai_image_provider.as_deref(),
        );
        let image_model_select = cx.new(|cx| {
            SelectState::new(image_pref_items, image_pref_index, window, cx).searchable(true)
        });
        let (voice_pref_items, voice_pref_index) = preferred_model_groups(
            &config,
            ModelRole::Voice,
            settings.ai_voice_provider.as_deref(),
        );
        let voice_model_select = cx.new(|cx| {
            SelectState::new(voice_pref_items, voice_pref_index, window, cx).searchable(true)
        });
        let keys = cx.new(|cx| {
            KeysPanel::new(
                config.clone(),
                secrets.clone(),
                text_model_select.clone(),
                image_model_select.clone(),
                voice_model_select.clone(),
                window,
                cx,
            )
        });
        let note_title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let note_author_input = cx.new(|cx| InputState::new(window, cx).placeholder("Author"));
        let note_url_input = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let note_name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let note_aliases_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Aliases, comma separated"));
        let note_description_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Description")
                .auto_grow(4, 10)
        });
        let initial_target = Template::by_id("nonfiction")
            .map(|template| template.default_target_words)
            .unwrap_or(60_000);
        if initial_target > 0 {
            new_target_input.update(cx, |input, cx| {
                input.set_value(util::format_count(initial_target), window, cx)
            });
        }
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search book..."));
        let insert_picker_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search..."));
        let font_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search fonts"));
        let fonts_modal_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search Google Fonts"));

        let theme_items = ThemeName::ALL
            .iter()
            .map(|name| name.label())
            .collect::<Vec<_>>();
        let theme_index = ThemeName::ALL
            .iter()
            .position(|name| *name == settings.theme)
            .unwrap_or(0);
        let theme_select = cx.new(|cx| {
            SelectState::new(theme_items, Some(IndexPath::new(theme_index)), window, cx)
                .searchable(true)
        });

        let language_items = Language::ALL
            .iter()
            .map(|language| language.label())
            .collect::<Vec<_>>();
        let language_index = Language::ALL
            .iter()
            .position(|language| *language == settings.language)
            .unwrap_or(0);
        let language_select = cx.new(|cx| {
            SelectState::new(
                language_items,
                Some(IndexPath::new(language_index)),
                window,
                cx,
            )
            .searchable(true)
        });

        let editor_sub = cx.subscribe_in(
            &editor,
            window,
            |this: &mut Self, _, event: &EditorEvent, window, cx| {
                match event {
                    EditorEvent::Changed => {
                        if !this.loading_doc {
                            this.schedule_save(cx);
                            this.schedule_pagination(cx);
                        }
                        this.selection_capture = None;
                        this.selection_menu = None;
                        this.reference_hover = None;
                        this.tag_hover = None;
                    }
                    EditorEvent::SelectionChanged => {
                        let current = this.editor.read(cx).selected_range();
                        if this
                            .selection_capture
                            .as_ref()
                            .is_some_and(|capture| capture.range != current)
                        {
                            this.selection_capture = None;
                        }
                        this.selection_menu = None;
                        this.reference_hover = None;
                        this.tag_hover = None;
                    }
                    EditorEvent::ContextMenu { at } => {
                        let (range, text) = {
                            let editor = this.editor.read(cx);
                            let mut range = editor.selected_range();
                            if range.is_empty() {
                                range = editor.doc().block_at(editor.cursor_offset()).range;
                            }
                            let text = editor.doc().slice(range.clone());
                            (range, text)
                        };
                        this.selection_capture = Some(SelectionCapture { range, text });
                        this.selection_menu = Some(*at);
                        this.insert_picker = None;
                        this.context_menu = None;
                        this.reference_hover = None;
                    }
                    EditorEvent::HoverReference { kind, id, at } => {
                        this.reference_hover = Some(ReferenceHover {
                            kind: *kind,
                            id: id.clone(),
                            at: *at,
                        });
                    }
                    EditorEvent::HoverReferenceEnd => {
                        this.reference_hover = None;
                    }
                    EditorEvent::HoverTag { tag, at } => {
                        this.reference_hover = None;
                        this.tag_hover = Some(TagHover {
                            tag: tag.clone(),
                            at: *at,
                        });
                    }
                    EditorEvent::HoverTagEnd => {
                        this.tag_hover = None;
                    }
                    EditorEvent::HoverCorrection { index, .. } => {
                        this.reference_hover = None;
                        this.tag_hover = None;
                        this.proofread_set_active(*index, cx);
                    }
                    EditorEvent::HoverCorrectionEnd => {}
                    EditorEvent::TagsChanged => {
                        if let Some(review) = this.inline_review.as_mut() {
                            review.error = Some("Tags changed".into());
                        }
                        this.tags_note = Some("Tags changed".into());
                        this.status = "Tags changed".into();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(6)).await;
                            let _ = this.update(cx, |app, cx| {
                                if app.tags_note.is_some() {
                                    app.tags_note = None;
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    EditorEvent::GoToPageRequested { page, at } => {
                        this.go_to_page = Some(GoToPage { at: *at });
                        this.page_input.update(cx, |input, cx| {
                            input.set_value(page.to_string(), window, cx)
                        });
                        let handle = this.page_input.read(cx).focus_handle(cx);
                        window.focus(&handle, cx);
                        this.selection_menu = None;
                        this.context_menu = None;
                        this.insert_picker = None;
                        this.view_menu = None;
                        this.tag_hover = None;
                    }
                }
                cx.notify();
            },
        );
        let note_idea_sub = cx.subscribe(
            &note_idea_editor,
            |_this: &mut Self, _, _: &EditorEvent, cx| {
                cx.notify();
            },
        );
        let editor_toolbar_sub = cx.subscribe_in(
            &editor_toolbar,
            window,
            |this: &mut Self, _, event: &EditorToolbarEvent, window, cx| {
                let EditorToolbarEvent::Insert { kind, at } = *event;
                let range = this.editor.read(cx).selected_range();
                this.insert_picker = Some(InsertPicker { kind, at, range });
                this.insert_picker_search
                    .update(cx, |input, cx| input.set_value("", window, cx));
                let handle = this.insert_picker_search.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
                this.selection_menu = None;
                cx.notify();
            },
        );
        let rename_sub = cx.subscribe_in(
            &rename_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    if this.new_node.is_some() {
                        this.create_node(window, cx);
                    } else if this.rename_target.is_some() {
                        this.commit_rename(cx);
                    }
                } else if this.new_node.is_some() && matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let book_search_sub = cx.subscribe(
            &book_search_input,
            |_this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let book_details_sub = cx.subscribe(
            &book_details_title_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.book_details_open {
                    this.commit_book_details(cx);
                }
            },
        );
        let book_details_author_sub = cx.subscribe(
            &book_details_author_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.book_details_open {
                    this.commit_book_details(cx);
                }
            },
        );
        let book_details_target_sub = cx.subscribe(
            &book_details_target_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.book_details_open {
                    this.commit_book_details(cx);
                }
            },
        );
        let page_input_sub = cx.subscribe_in(
            &page_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.go_to_page.is_some() {
                    this.commit_go_to_page(window, cx);
                }
            },
        );
        let search_sub = cx.subscribe(
            &search_input,
            |_this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let insert_picker_search_sub = cx.subscribe(
            &insert_picker_search,
            |_this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let cover_font_sub = cx.subscribe(
            &cover_font_select,
            |this: &mut Self, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(font)) = event {
                    this.cover_design.title_font = font.clone();
                    cx.notify();
                }
            },
        );
        let cover_model_sub = cx.subscribe(
            &cover_model_select,
            |this: &mut Self, _, event: &SelectEvent<Vec<ModelOption>>, cx| {
                if let SelectEvent::Confirm(Some(option)) = event {
                    this.cover_design.model = option.clone();
                    cx.notify();
                }
            },
        );
        let text_pref_sub = cx.subscribe(
            &text_model_select,
            |this: &mut Self, _, event: &SelectEvent<PreferredList>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.apply_preferred_model(ModelRole::Text, value.clone(), cx);
                }
            },
        );
        let image_pref_sub = cx.subscribe(
            &image_model_select,
            |this: &mut Self, _, event: &SelectEvent<PreferredList>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.apply_preferred_model(ModelRole::Image, value.clone(), cx);
                }
            },
        );
        let voice_pref_sub = cx.subscribe(
            &voice_model_select,
            |this: &mut Self, _, event: &SelectEvent<PreferredList>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.apply_preferred_model(ModelRole::Voice, value.clone(), cx);
                }
            },
        );
        let cover_author_sub = cx.subscribe(
            &cover_author_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = this.cover_author_input.read(cx).text().to_string();
                    this.cover_design.author = text;
                    cx.notify();
                }
            },
        );
        let cover_prompt_sub = cx.subscribe(
            &cover_prompt,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = this.cover_prompt.read(cx).text().to_string();
                    this.cover_design.prompt = text;
                    cx.notify();
                }
            },
        );
        let cover_subtitle_sub = cx.subscribe(
            &cover_subtitle_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = this.cover_subtitle_input.read(cx).text().to_string();
                    this.cover_design.subtitle = if text.trim().is_empty() {
                        None
                    } else {
                        Some(text)
                    };
                    cx.notify();
                }
            },
        );
        let cover_headline_sub = cx.subscribe(
            &cover_headline_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.cover_design.headline =
                        this.cover_headline_input.read(cx).text().to_string();
                    this.cover_blurb_ai = false;
                    cx.notify();
                }
            },
        );
        let cover_blurb_sub = cx.subscribe(
            &cover_blurb_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.cover_design.blurb = this.cover_blurb_input.read(cx).text().to_string();
                    this.cover_blurb_ai = false;
                    cx.notify();
                }
            },
        );
        let cover_bio_sub = cx.subscribe(
            &cover_bio_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.cover_design.author_bio = this.cover_bio_input.read(cx).text().to_string();
                    cx.notify();
                }
            },
        );
        let cover_publisher_sub = cx.subscribe(
            &cover_publisher_input,
            |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.cover_design.publisher =
                        this.cover_publisher_input.read(cx).text().to_string();
                    cx.notify();
                }
            },
        );

        let font_search_sub = cx.subscribe(&font_search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let fonts_modal_search_sub =
            cx.subscribe(&fonts_modal_search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });

        let mut subscriptions = vec![
            editor_sub,
            note_idea_sub,
            editor_toolbar_sub,
            assistant_sub,
            rename_sub,
            book_search_sub,
            book_details_sub,
            book_details_author_sub,
            book_details_target_sub,
            page_input_sub,
            search_sub,
            insert_picker_search_sub,
            cover_font_sub,
            cover_model_sub,
            text_pref_sub,
            image_pref_sub,
            voice_pref_sub,
            cover_author_sub,
            cover_subtitle_sub,
            cover_prompt_sub,
            cover_headline_sub,
            cover_blurb_sub,
            cover_bio_sub,
            cover_publisher_sub,
            font_search_sub,
            fonts_modal_search_sub,
        ];
        subscriptions.push(cx.subscribe(
            &theme_select,
            |this: &mut Self, _, event: &SelectEvent<Vec<&'static str>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(name) = ThemeName::from_label(*label)
                {
                    this.settings.theme = name;
                    this.settings.save();
                    this.apply_appearance(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &language_select,
            |this: &mut Self, _, event: &SelectEvent<Vec<&'static str>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(language) = Language::from_label(*label)
                {
                    this.set_language(language, cx);
                }
            },
        ));
        {
            let entity = cx.entity();
            let observer = window.observe_window_appearance(move |_window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.settings.appearance == AppearanceMode::System {
                        app.apply_appearance(cx);
                    }
                });
            });
            subscriptions.push(observer);
        }

        let mut app = Self {
            route: Route::Welcome,
            settings_section: SettingsSection::General,
            dark,
            theme,
            welcome_mark_start,
            project: None,
            current: None,
            editor,
            assistant,
            keys,
            ai_config: config,
            context,
            status: "Ready".into(),
            notice: None,
            recents: recent::load(),
            settings,
            save_task: None,
            pagination: None,
            pagination_counting: false,
            pagination_key: 0,
            pagination_token: 0,
            pagination_task: None,
            pagination_debounce: None,
            open_task: None,
            export_task: None,
            export_open: false,
            export_format: ExportFormat::Pdf,
            export_busy: false,
            export_note: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
            focus_mode: false,
            inspector_visible: false,
            center_tab: CenterTab::Write,
            codex_kind: CodexKind::Character,
            snapshot_label: "—".into(),
            snapshot_count: 0,
            word_log: WordLog::default(),
            progress_open: false,
            research: Library::default(),
            ideas: IdeaBoard::default(),
            codex: Codex::default(),
            note_dialog: None,
            note_delete: None,
            note_title_input,
            note_author_input,
            note_url_input,
            note_idea_editor,
            note_idea_toolbar,
            editor_toolbar,
            insert_picker: None,
            insert_picker_search,
            reference_hover: None,
            tag_hover: None,
            tags_note: None,
            go_to_page: None,
            page_input,
            note_name_input,
            note_aliases_input,
            note_description_input,
            note_image: None,
            ai_today: 0,
            loading_doc: false,
            new_title_input,
            new_author_input,
            new_target_input,
            new_template: "nonfiction".into(),
            new_use_parts: true,
            new_matter: Template::by_id("nonfiction")
                .map(|template| nugget_core::MatterChoice::from_defaults(&template.matter))
                .unwrap_or_default(),
            new_matter_edited: false,
            new_matter_by_template: std::collections::HashMap::new(),
            new_pages_open: false,
            new_format: "feature".into(),
            context_menu: None,
            view_menu: None,
            format_menu: None,
            selection_capture: None,
            selection_menu: None,
            inline_review: None,
            proofread: None,
            book_menu_open: false,
            book_details_open: false,
            book_details_title_input,
            book_details_tab: crate::book_details::DetailsTab::Book,
            matter_picker_open: false,
            publishing_form,
            book_details_author_input,
            book_details_target_input,
            book_details_spelling: Spelling::default(),
            delete_book_open: false,
            book_options: Vec::new(),
            book_search_input,
            new_node: None,
            rename_target: None,
            rename_input,
            synopsis_target: None,
            synopsis_input,
            delete_target: None,
            search_input,
            font_menu: None,
            font_search_input,
            fonts_modal: None,
            fonts_modal_search,
            fonts_modal_token: 0,
            fonts_catalogue: None,
            fonts_catalogue_loading: false,
            fonts_catalogue_unavailable: false,
            fonts_catalogue_task: None,
            font_download_task: None,
            theme_select,
            language_select,
            runtime,
            secrets,
            cover_prompt,
            cover_author_input,
            cover_subtitle_input,
            cover_headline_input,
            cover_blurb_input,
            cover_bio_input,
            cover_publisher_input,
            cover_font_select,
            cover_model_select,
            text_model_select,
            image_model_select,
            voice_model_select,
            cover_design: CoverDesign::for_book("", "", "", TITLE_FONTS[0], &cover_default_model),
            cover_art: None,
            cover_own_front: None,
            cover_own_spine: None,
            cover_own_back: None,
            cover_history: Vec::new(),
            cover_variations: Vec::new(),
            cover_latest: Vec::new(),
            cover_art_ai: false,
            cover_selected: 0,
            cover_generating: false,
            cover_status: String::new(),
            cover_prompt_status: String::new(),
            cover_prompt_status_token: 0,
            cover_draft_status: String::new(),
            cover_draft_status_token: 0,
            cover_task: None,
            cover_handle: None,
            cover_pages: 0,
            cover_pages_counting: false,
            cover_barcode_art: None,
            cover_photo_art: None,
            cover_prompt_suggestions: Vec::new(),
            cover_prompt_running: false,
            cover_prompt_task: None,
            cover_draft_running: false,
            cover_draft_task: None,
            cover_blurb_ai: false,
            cover_show_history: false,
            cover_preview: None,
            cover_preview_prev: None,
            cover_art_analysis: None,
            cover_art_analysis_key: String::new(),
            cover_preview_dims: (0.0, 0.0, 0.0),
            cover_measurements: None,
            cover_preview_key: String::new(),
            cover_preview_token: 0,
            cover_preview_task: None,
            player: nugget_audio::AudioPlayer::new(),
            reading: None,
            reading_serial: 0,
            reading_ticker: None,
            ticker_alive: false,
            voice_confirm: None,
            narration_panel: None,
            voice_list: crate::narration::VoiceList::default(),
            local_downloads: HashMap::new(),
            local_errors: HashMap::new(),
            voice_preview_task: None,
            read_aloud_scroll: gpui::ScrollHandle::new(),
            read_aloud_followed: None,
        };

        if let Some(project) = project {
            app.open_project_object(project, window, cx);
        }

        // Save the open chapter even when the window is closed without ⌘Q.
        let entity = cx.entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = entity.update(cx, |app, cx| app.save_now(cx));
            true
        });

        app
    }

    // ------------------------------------------------------------- projects

    pub(crate) fn open_project_object(
        &mut self,
        mut project: Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_node = None;
        let search_placeholder = if project.template.is_script() {
            "Search script…"
        } else {
            "Search book..."
        };
        self.search_input.update(cx, |input, cx| {
            input.set_placeholder(search_placeholder, window, cx)
        });
        // A reading belongs to the book it started in.
        self.welcome_mark_start = None;
        self.stop_reading(cx);
        self.narration_panel = None;
        self.voice_confirm = None;
        self.voice_list = crate::narration::VoiceList::default();
        // Rebuilt below once the book is in place.
        let first = first_text_node(&project);
        let rules = project.template.input_rules;
        let rewrites = project.template.assistant.rewrites_enabled;
        let template_id = project.template.id.clone();
        let insert_kinds = match template_id.as_str() {
            // Non-fiction writers pull sources and loose ideas into the prose.
            "nonfiction" => vec![InsertKind::Research, InsertKind::Idea],
            // Fiction and screenplays reference characters, places and objects.
            "fiction" | "screenplay" => vec![InsertKind::Codex],
            _ => Vec::new(),
        };
        let script_elements = if nugget_core::is_script(&template_id) {
            crate::menus::script_elements(&template_id).to_vec()
        } else {
            Vec::new()
        };
        let research = Library::load(&project).unwrap_or_default();
        let ideas = IdeaBoard::load(&project).unwrap_or_default();
        let codex = Codex::load(&project).unwrap_or_default();
        let word_log = WordLog::load(&project).unwrap_or_default();
        let (snapshot_label, snapshot_count) = snapshot_info(&project);
        let ai_today = ai_requests_today(&project);

        crate::font_library::load_project_fonts(cx, project.root());
        if let Some(book_typography) = project.book.typography.clone() {
            self.settings.typography = Typography {
                title: book_typography.title,
                subtitle: book_typography.subtitle,
                body: book_typography.body,
                note: book_typography.note,
            };
            self.settings.save();
        } else if !project.template.is_script()
            && crate::font_library::typography_uses_downloaded(&self.settings.typography)
        {
            let typography = self.settings.typography.clone();
            if let Err(err) = crate::font_library::sync_project_fonts(&mut project, &typography) {
                tracing::error!("couldn't copy fonts into the book: {err}");
            }
        }
        let style = self.editor_style();
        let remove_paste_markers = self.settings.remove_paste_markers;
        let nonfiction = template_id == "nonfiction";
        // Audio and video scripts use the same speaker/line elements.
        let screenplay = nugget_core::is_script(&template_id);
        self.editor.update(cx, move |editor, cx| {
            editor.set_screenplay(screenplay);
            editor.set_input_rules(InputRules {
                block_prefixes: rules.block_prefixes,
                smart_quotes: rules.smart_quotes,
                smart_dashes: rules.smart_dashes,
                remove_paste_markers,
            });
            editor.set_style(style, cx);
        });
        self.editor_toolbar.update(cx, move |toolbar, cx| {
            toolbar.set_insert_kinds(insert_kinds, cx);
            toolbar.set_tag_groups(nonfiction, cx);
            toolbar.set_script_elements(script_elements, cx);
        });
        self.assistant.update(cx, |assistant, cx| {
            assistant.set_rewrites_enabled(rewrites, cx);
            assistant.set_template(&template_id, cx);
        });

        self.project = Some(project);
        self.view_menu = None;
        self.book_details_open = false;
        self.go_to_page = None;
        // Page counts belong to the previous book; wait for the first pass to
        // finish before showing a total or placing margin markers.
        self.pagination = None;
        self.pagination_key = 0;
        self.current = first;
        self.insert_picker = None;
        self.selection_menu = None;
        self.proofread = None;
        self.assistant
            .update(cx, |assistant, cx| assistant.cancel_proofread(cx));
        self.snapshot_label = snapshot_label;
        self.snapshot_count = snapshot_count;
        self.word_log = word_log;
        self.progress_open = false;
        self.research = research;
        self.ideas = ideas;
        self.codex = codex;
        self.note_dialog = None;
        self.note_delete = None;
        self.codex_kind = CodexKind::Character;
        self.ai_today = ai_today;
        self.route = Route::Project;
        self.center_tab = CenterTab::Write;
        self.focus_mode = false;
        self.inspector_visible = false;
        self.status = "Saved".into();
        self.tags_note = None;
        self.notice = None;
        // Seed today's baseline so the daily-progress modal starts at zero
        // for a book opened for the first time today.
        let today = chrono::Local::now().date_naive();
        if !self.word_log.days.contains_key(&today) {
            let total = self.project.as_ref().map(|p| p.total_words()).unwrap_or(0);
            self.word_log.record(today, total);
            if let Some(project) = self.project.as_ref() {
                let _ = self.word_log.save(project);
            }
        }
        self.refresh_context();
        if let Some(project) = self.project.as_ref() {
            self.recents = recent::record(project);
        }

        match first {
            Some(id) => self.load_node_doc(id, cx),
            None => {
                self.loading_doc = true;
                self.editor
                    .update(cx, |editor, cx| editor.set_doc(ChapterDoc::default(), cx));
                self.loading_doc = false;
            }
        }
        self.start_pagination(cx);
        self.refresh_menus(cx);
        cx.notify();
    }

    pub(crate) fn open_project_path(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Project::open(&path) {
            Ok(project) => self.open_project_object(project, window, cx),
            Err(err) => {
                self.route = Route::Welcome;
                self.notice = Some(format!("Couldn't open {}: {err}", path.display()).into());
            }
        }
        cx.notify();
    }

    pub(crate) fn open_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open a Nugget project".into()),
        });
        self.notice = Some("Choose a project folder…".into());
        self.open_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |app, cx| match picked {
                    Some(path) => {
                        app.open_project_path(path, window, cx);
                        app.editor.update(cx, |editor, cx| editor.focus(window, cx));
                    }
                    None => {
                        app.notice = Some("Open cancelled".into());
                        cx.notify();
                    }
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        self.stop_reading(cx);
        self.close_narration_panel(cx);
        self.voice_confirm = None;
        self.project = None;
        self.current = None;
        self.new_node = None;
        self.rename_target = None;
        self.synopsis_target = None;
        self.delete_target = None;
        self.view_menu = None;
        self.format_menu = None;
        self.font_menu = None;
        if self.fonts_modal.take().is_some() {
            self.fonts_modal_token = self.fonts_modal_token.wrapping_add(1);
        }
        self.book_details_open = false;
        self.go_to_page = None;
        self.insert_picker = None;
        self.selection_menu = None;
        self.proofread = None;
        self.assistant
            .update(cx, |assistant, cx| assistant.cancel_proofread(cx));
        self.editor_toolbar.update(cx, |toolbar, cx| {
            toolbar.set_insert_kinds(Vec::new(), cx);
            toolbar.set_script_elements(Vec::new(), cx);
        });
        self.route = Route::Welcome;
        self.welcome_mark_start = None;
        self.recents = recent::load();
        self.loading_doc = true;
        self.editor
            .update(cx, |editor, cx| editor.set_doc(ChapterDoc::default(), cx));
        self.editor
            .update(cx, |editor, cx| editor.set_corrections(Vec::new(), cx));
        self.loading_doc = false;
        self.assistant
            .update(cx, |assistant, cx| assistant.clear(cx));
        self.search_input.update(cx, |input, cx| {
            input.set_placeholder("Search book...", window, cx)
        });
        self.refresh_context();
        window.set_window_title("Nugget");
        self.refresh_menus(cx);
        cx.notify();
    }

    pub(crate) fn open_book_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.book_options = recent::all();
        self.book_menu_open = true;
        self.view_menu = None;
        self.format_menu = None;
        self.book_search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.book_search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn close_book_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.book_menu_open = false;
        if self.project.is_some() {
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
        }
        cx.notify();
    }

    pub(crate) fn choose_book(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.book_menu_open = false;
        self.save_now(cx);
        self.open_project_path(path, window, cx);
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn show_all_books(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.book_menu_open = false;
        self.close_project(window, cx);
    }

    pub(crate) fn request_book_delete(&mut self, cx: &mut Context<Self>) {
        self.book_menu_open = false;
        self.delete_book_open = true;
        cx.notify();
    }

    pub(crate) fn begin_book_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((title, author, target, spelling)) = self.project.as_ref().map(|project| {
            (
                project.book.title.clone(),
                project.book.author.clone(),
                project.book.target_words,
                project.book.spelling,
            )
        }) else {
            return;
        };
        self.book_menu_open = false;
        self.book_details_open = true;
        self.book_details_tab = crate::book_details::DetailsTab::Book;
        self.book_details_spelling = spelling;
        self.fill_publishing_form(window, cx);
        self.book_details_title_input
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.book_details_author_input
            .update(cx, |input, cx| input.set_value(author, window, cx));
        self.book_details_target_input.update(cx, |input, cx| {
            input.set_value(
                if target > 0 {
                    target.to_string()
                } else {
                    String::new()
                },
                window,
                cx,
            )
        });
        let handle = self.book_details_title_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn commit_book_details(&mut self, cx: &mut Context<Self>) {
        if !self.book_details_open {
            return;
        }
        let title = self
            .book_details_title_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        let author = self
            .book_details_author_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        let target_text = self
            .book_details_target_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        if title.is_empty() {
            self.status = "A book title is required.".into();
            cx.notify();
            return;
        }
        let target = if target_text.is_empty() {
            0
        } else {
            let cleaned: String = target_text
                .chars()
                .filter(|ch| *ch != ',' && !ch.is_whitespace())
                .collect();
            if cleaned.is_empty() {
                0
            } else {
                match cleaned.parse::<u32>() {
                    Ok(target) => target,
                    Err(_) => {
                        self.status = "Word target must be a number.".into();
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let Some((subtitle, isbn, publishing)) = self.read_publishing_form(cx) else {
            self.book_details_tab = crate::book_details::DetailsTab::Publishing;
            self.status = "Check the highlighted publishing details.".into();
            cx.notify();
            return;
        };
        let Some(project) = self.project.as_mut() else {
            return;
        };
        let old = (
            project.book.title.clone(),
            project.book.author.clone(),
            project.book.target_words,
            project.book.spelling,
        );
        let old_publishing = (
            project.book.subtitle.clone(),
            project.book.isbn.clone(),
            project.book.publishing.clone(),
        );
        project.book.subtitle = subtitle;
        project.book.isbn = isbn;
        project.book.publishing = publishing;
        project.book.title = title.clone();
        project.book.author = author;
        project.book.target_words = target;
        project.book.spelling = self.book_details_spelling;
        let result = match project.save() {
            Ok(()) => Ok(recent::record(project)),
            Err(err) => {
                project.book.title = old.0;
                project.book.author = old.1;
                project.book.target_words = old.2;
                project.book.spelling = old.3;
                project.book.subtitle = old_publishing.0;
                project.book.isbn = old_publishing.1;
                project.book.publishing = old_publishing.2;
                Err(err)
            }
        };
        match result {
            Ok(recents) => {
                self.recents = recents;
                self.book_details_open = false;
                self.status = "Saved".into();
            }
            Err(err) => {
                self.status = format!("Couldn't update the book details: {err}").into();
            }
        }
        cx.notify();
    }

    pub(crate) fn cancel_book_details(&mut self, cx: &mut Context<Self>) {
        self.book_details_open = false;
        cx.notify();
    }

    pub(crate) fn set_book_details_spelling(&mut self, spelling: Spelling, cx: &mut Context<Self>) {
        self.book_details_spelling = spelling;
        cx.notify();
    }

    pub(crate) fn cancel_book_delete(&mut self, cx: &mut Context<Self>) {
        self.delete_book_open = false;
        cx.notify();
    }

    pub(crate) fn confirm_book_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_book_open = false;
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let root = project.root().to_path_buf();
        let title = project.book.title.clone();
        match std::fs::remove_dir_all(&root) {
            Ok(()) => {
                recent::forget(&root);
                // Clear the project without `close_project`, which would save
                // into the directory we just removed.
                self.project = None;
                self.current = None;
                self.route = Route::Welcome;
                self.research = Default::default();
                self.ideas = Default::default();
                self.codex = Default::default();
                self.note_dialog = None;
                self.note_delete = None;
                self.book_menu_open = false;
                self.recents = recent::load();
                self.loading_doc = true;
                self.editor
                    .update(cx, |editor, cx| editor.set_doc(ChapterDoc::default(), cx));
                self.loading_doc = false;
                self.assistant
                    .update(cx, |assistant, cx| assistant.clear(cx));
                self.refresh_context();
                window.set_window_title("Nugget");
                let notice: SharedString = format!("Deleted “{title}”.").into();
                self.notice = Some(notice.clone());
                self.status = "Saved".into();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    let _ = this.update(cx, |app, cx| {
                        if app.notice.as_ref() == Some(&notice) {
                            app.notice = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            Err(err) => {
                self.notice = Some(format!("Couldn't delete “{title}”: {err}").into());
                cx.notify();
            }
        }
    }

    // ---------------------------------------------------------------- cover

    fn cover_default_model_id(&self) -> String {
        if let Some(id) = self.settings.ai_image_provider.as_ref()
            && self
                .ai_config
                .providers
                .get(id)
                .is_some_and(|provider| provider.kind.is_image())
        {
            return id.clone();
        }
        self.ai_config
            .providers_for(ModelRole::Image)
            .next()
            .map(|(id, _)| id.to_string())
            .unwrap_or_default()
    }

    pub(crate) fn cover_image_provider(&self) -> Option<(String, ProviderConfig)> {
        if let Some(provider) = self.ai_config.providers.get(&self.cover_design.model) {
            if matches!(provider.kind, ProviderKind::OpenAiImages) {
                return Some((self.cover_design.model.clone(), provider.clone()));
            }
        }
        let id = self.cover_default_model_id();
        self.ai_config
            .providers
            .get(&id)
            .filter(|provider| matches!(provider.kind, ProviderKind::OpenAiImages))
            .map(|provider| (id, provider.clone()))
    }

    /// The aspect ratio of the front artwork area: trim plus the outer, top
    /// and bottom bleed.
    fn cover_artwork_ratio(&self) -> f32 {
        let Some(project) = self.project.as_ref() else {
            return 2.0 / 3.0;
        };
        let (trim_w, trim_h) = project.template.export.trim_inches();
        let spec = nugget_export::printer_spec(self.cover_design.printer.export_printer());
        (trim_w + spec.bleed) / (trim_h + spec.bleed * 2.0)
    }

    /// Re-sample the artwork when the image, trim, bleed or text positions
    /// change. The result is cached so it is not decoded on every frame.
    fn ensure_cover_art_analysis(&mut self) {
        let Some(project) = self.project.as_ref() else {
            self.cover_art_analysis = None;
            self.cover_art_analysis_key.clear();
            return;
        };
        let (trim_w, trim_h) = project.template.export.trim_inches();
        let bleed = nugget_export::printer_spec(self.cover_design.printer.export_printer()).bleed;
        let title_top = matches!(self.cover_design.title_position, TitlePosition::Top);
        let title_center = matches!(self.cover_design.title_position, TitlePosition::Center);
        let author_top = matches!(self.cover_design.author_position, AuthorPosition::Top);
        let pointer = self
            .cover_art
            .as_ref()
            .map(|art| Arc::as_ptr(&art.bytes) as usize)
            .unwrap_or(0);
        let key =
            format!("{pointer}|{trim_w}|{trim_h}|{bleed}|{title_top}|{title_center}|{author_top}");
        if key == self.cover_art_analysis_key {
            return;
        }
        self.cover_art_analysis_key = key;
        self.cover_art_analysis = match &self.cover_art {
            Some(art) => nugget_export::analyze_artwork(
                art.bytes.as_slice(),
                (trim_w, trim_h),
                bleed,
                title_top,
                title_center,
                author_top,
            ),
            None => None,
        };
    }

    /// Everything the Typst cover layout needs, built from the current design.
    /// `preview` adds faint editorial placeholders that are never exported.
    fn cover_options(&mut self, preview: bool) -> Option<nugget_export::CoverOptions> {
        self.ensure_cover_art_analysis();
        let project = self.project.as_ref()?;
        let (trim_w, trim_h) = project.template.export.trim_inches();
        let printer = self.cover_design.printer.export_printer();
        let spec = nugget_export::printer_spec(printer);
        let pages = if self.cover_pages > 0 {
            self.cover_pages
        } else {
            self.cover_design.page_count.unwrap_or(1)
        };
        let spine =
            nugget_export::spine_width_for(pages, self.cover_design.paper.export_paper(), printer);
        let design = &self.cover_design;
        let artwork = self
            .cover_art
            .as_ref()
            .map(|art| nugget_export::CoverImage {
                name: format!("artwork.{}", art.extension),
                bytes: art.bytes.as_slice().to_vec(),
            });
        let barcode_image = self
            .cover_barcode_art
            .as_ref()
            .map(|art| nugget_export::CoverImage {
                name: format!("barcode.{}", art.extension),
                bytes: art.bytes.as_slice().to_vec(),
            });
        let author_photo = self
            .cover_photo_art
            .as_ref()
            .map(|art| nugget_export::CoverImage {
                name: format!("author.{}", art.extension),
                bytes: art.bytes.as_slice().to_vec(),
            });
        let own_image = |art: &Option<CoverArt>, part: &str| {
            art.as_ref().map(|art| nugget_export::CoverImage {
                name: format!("own-{part}.{}", art.extension),
                bytes: art.bytes.as_slice().to_vec(),
            })
        };
        let own_front = own_image(&self.cover_own_front, "front");
        let own_spine = own_image(&self.cover_own_spine, "spine");
        let own_back = own_image(&self.cover_own_back, "back");
        let barcode = match design.barcode {
            BarcodeChoice::None => nugget_export::BarcodeMode::None,
            BarcodeChoice::Printer => nugget_export::BarcodeMode::Printer,
            BarcodeChoice::Upload => {
                if barcode_image.is_some() {
                    nugget_export::BarcodeMode::Image
                } else {
                    nugget_export::BarcodeMode::Printer
                }
            }
        };
        let analysis = self.cover_art_analysis;
        let auto = self.cover_art.is_some() && design.text_color_auto.unwrap_or(true);
        let (title_color, author_color) = if auto {
            analysis
                .map(|analysis| {
                    (
                        contrast_text(analysis.title_luma),
                        contrast_text(analysis.author_luma),
                    )
                })
                .unwrap_or((design.text_color, design.text_color))
        } else {
            (design.text_color, design.text_color)
        };
        let (back_bg, back_text, spine_bg, spine_text) = if design.use_front_background {
            match analysis {
                Some(analysis) => {
                    let bg = calm_color(analysis.spine_edge, analysis.spine_edge_luma);
                    let text = contrast_text(color_luma(bg));
                    (bg, text, bg, text)
                }
                None => {
                    let text = contrast_text(color_luma(design.bg_color));
                    (design.bg_color, text, design.bg_color, text)
                }
            }
        } else {
            let text = contrast_text(color_luma(design.bg_color));
            (design.bg_color, text, design.bg_color, text)
        };
        Some(nugget_export::CoverOptions {
            trim: (trim_w, trim_h),
            spine,
            bleed: spec.bleed,
            safe: spec.safe,
            pages,
            min_spine_pages: spec.min_spine_pages,
            spine_text_margin: spec.spine_text_margin,
            title: project.book.title.clone(),
            subtitle: design.subtitle.clone().unwrap_or_default(),
            author: design.author.clone(),
            title_font: crate::settings::font_family(&design.title_font).to_string(),
            body_font: crate::settings::font_family(&self.settings.typography.body).to_string(),
            title_style: design.title_style,
            title_size_pt: design.title_size,
            title_top: matches!(design.title_position, TitlePosition::Top),
            title_center: matches!(design.title_position, TitlePosition::Center),
            author_top: matches!(design.author_position, AuthorPosition::Top),
            keep_text_readable: design.keep_text_readable,
            title_color,
            author_color,
            text_color: design.text_color,
            bg_color: design.bg_color,
            back_bg,
            back_text,
            spine_bg,
            spine_text,
            headline: design.headline.clone(),
            blurb: design.blurb.clone(),
            author_bio: design.author_bio.clone(),
            publisher: design.publisher.clone(),
            barcode,
            barcode_image,
            author_photo,
            match_front: design.use_front_background,
            show_spine_text: design.show_spine_text,
            spine_top_to_bottom: matches!(design.spine_direction, SpineDirection::TopToBottom),
            artwork,
            my_files: matches!(design.mode, CoverMode::MyFiles),
            own_front,
            own_spine,
            own_back,
            preview,
            ai_generated: design.ai_generated || self.cover_history.iter().any(|art| art.ai),
        })
    }

    /// Re-render the Typst preview when the design changed, debounced off the
    /// UI thread. The previous image stays visible until the new one is ready.
    pub(crate) fn sync_cover_preview(&mut self, cx: &mut Context<Self>) {
        let art = self
            .cover_art
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let barcode = self
            .cover_barcode_art
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let photo = self
            .cover_photo_art
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let own_front = self
            .cover_own_front
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let own_spine = self
            .cover_own_spine
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let own_back = self
            .cover_own_back
            .as_ref()
            .map(|art| Arc::as_ptr(&art.image) as usize)
            .unwrap_or(0);
        let mut layout = self.cover_design.clone();
        layout.view = CoverView::Front;
        layout.guides = false;
        layout.history.clear();
        let key = format!(
            "{layout:?}|{}|{art}|{barcode}|{photo}|{own_front}|{own_spine}|{own_back}",
            self.cover_pages
        );
        if self.cover_preview_key != key {
            self.cover_preview_key = key;
            self.schedule_cover_preview(cx);
        }
    }

    fn schedule_cover_preview(&mut self, cx: &mut Context<Self>) {
        let Some(options) = self.cover_options(true) else {
            return;
        };
        self.cover_preview_token = self.cover_preview_token.wrapping_add(1);
        let token = self.cover_preview_token;
        self.cover_preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (svg, measurements) = nugget_export::render_cover(&options)?;
                    Ok::<_, nugget_export::ExportError>((svg, options, measurements))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.cover_preview_token != token {
                    return;
                }
                match result {
                    Ok((svg, options, measurements)) => {
                        let (wrap_w, wrap_h) = options.wrap_size();
                        let image = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
                        // Keep the old render underneath the new one until the
                        // new SVG has been decoded by the renderer.
                        app.cover_preview_prev = app.cover_preview.replace(image);
                        app.cover_preview_dims = (wrap_w, wrap_h, options.spine);
                        app.cover_measurements = Some(measurements);
                    }
                    Err(err) => app.cover_status = format!("Preview: {err}"),
                }
                cx.notify();
            });
        }));
    }

    /// Real layout values for the print check: text safe area, barcode
    /// clearance, spine text and artwork resolution.
    pub(crate) fn cover_checks(&self) -> CoverChecks {
        let Some(project) = self.project.as_ref() else {
            return CoverChecks {
                safe: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: "Open a book first.".into(),
                },
                barcode: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                spine: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                artwork: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                title: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                blurb: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                contrast: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
                files: CoverCheck {
                    state: CheckState::NotApplicable,
                    message: String::new(),
                },
            };
        };
        let (trim_w, trim_h) = project.template.export.trim_inches();
        let printer = self.cover_design.printer.export_printer();
        let spec = nugget_export::printer_spec(printer);
        let pages = if self.cover_pages > 0 {
            self.cover_pages
        } else {
            self.cover_design.page_count.unwrap_or(0)
        };
        let spine = nugget_export::spine_width_for(
            pages.max(1),
            self.cover_design.paper.export_paper(),
            printer,
        );
        let barcode = if matches!(self.cover_design.barcode, BarcodeChoice::None) {
            None
        } else {
            let x = spec.bleed + trim_w
                - nugget_export::BARCODE_INSET_INCHES
                - nugget_export::BARCODE_WIDTH_INCHES;
            let y = spec.bleed + trim_h
                - nugget_export::BARCODE_INSET_INCHES
                - nugget_export::BARCODE_HEIGHT_INCHES;
            Some(nugget_export::CoverBox {
                x,
                y,
                w: nugget_export::BARCODE_WIDTH_INCHES,
                h: nugget_export::BARCODE_HEIGHT_INCHES,
            })
        };
        let geometry = nugget_export::CoverTextGeometry {
            trim: (trim_w, trim_h),
            spine,
            bleed: spec.bleed,
            safe: spec.safe,
            margin: nugget_export::design_margin((trim_w, trim_h)),
            spine_text_margin: spec.spine_text_margin,
            barcode,
        };
        let measuring = || CoverCheck {
            state: CheckState::Info,
            message: "Measuring the layout…".into(),
        };

        // --- text in the safe area and barcode clearance ----------------
        let (safe_check, barcode_check) = match self.cover_measurements.as_ref() {
            Some(measurements) => {
                let issues = nugget_export::cover_text_issues(&geometry, measurements);
                let worst = issues
                    .iter()
                    .filter(|issue| issue.kind == nugget_export::CoverIssueKind::OutsideSafeArea)
                    .max_by(|a, b| a.amount.total_cmp(&b.amount));
                let safe_check = match worst {
                    Some(issue) => CoverCheck {
                        state: CheckState::Warning,
                        message: format!(
                            "{} is {:.2} in outside the safe area on the {}.",
                            issue.element,
                            issue.amount,
                            issue.area.label()
                        ),
                    },
                    None => CoverCheck {
                        state: CheckState::Passed,
                        message: "All text sits inside the safe area.".into(),
                    },
                };
                let barcode_check = if matches!(self.cover_design.barcode, BarcodeChoice::None) {
                    CoverCheck {
                        state: CheckState::NotApplicable,
                        message: "No barcode area reserved.".into(),
                    }
                } else if let Some(issue) = issues
                    .iter()
                    .find(|issue| issue.kind == nugget_export::CoverIssueKind::OverlapsBarcode)
                {
                    CoverCheck {
                        state: CheckState::Warning,
                        message: format!(
                            "{} overlaps the barcode area on the back.",
                            issue.element
                        ),
                    }
                } else {
                    CoverCheck {
                        state: CheckState::Passed,
                        message: "The barcode corner is clear.".into(),
                    }
                };
                (safe_check, barcode_check)
            }
            None => (measuring(), measuring()),
        };

        // --- spine text -------------------------------------------------
        let spine_allowed = pages >= spec.min_spine_pages
            && (spine - 2.0 * spec.spine_text_margin).max(0.0) * 72.0 >= 2.0;
        let spine_check = if pages == 0 {
            CoverCheck {
                state: CheckState::Info,
                message: "Counting pages…".into(),
            }
        } else if pages < spec.min_spine_pages {
            CoverCheck {
                state: CheckState::Info,
                message: format!("Spine prints plain: needs {}+ pages.", spec.min_spine_pages),
            }
        } else if !self.cover_design.show_spine_text {
            CoverCheck {
                state: CheckState::Info,
                message: "Spine text is off.".into(),
            }
        } else if !spine_allowed {
            CoverCheck {
                state: CheckState::Warning,
                message: "The spine is too thin for text. Add pages or use thicker paper.".into(),
            }
        } else if let Some(fit) = self
            .cover_measurements
            .as_ref()
            .and_then(|measurements| measurements.spine_fit())
        {
            if fit.title_pt <= 0.0 {
                CoverCheck {
                    state: CheckState::Warning,
                    message: "Title is too long for the spine. Shorten it or add a short title in book settings.".into(),
                }
            } else if fit.author_pt <= 0.0 {
                CoverCheck {
                    state: CheckState::Info,
                    message: "The title fits the spine; the author name is hidden.".into(),
                }
            } else {
                CoverCheck {
                    state: CheckState::Passed,
                    message: "Spine text fits inside the spine margins.".into(),
                }
            }
        } else {
            measuring()
        };

        // --- artwork resolution ----------------------------------------
        let artwork_check = match self.cover_art.as_ref() {
            None => CoverCheck {
                state: CheckState::NotApplicable,
                message: "No artwork, plain background.".into(),
            },
            Some(art) if art.extension == "svg" => CoverCheck {
                state: CheckState::Passed,
                message: "Vector artwork: resolution is fine".into(),
            },
            Some(art) => match (art.width, art.height) {
                (Some(w), Some(h)) => {
                    // The artwork now covers the front trim plus the outer,
                    // top and bottom bleed.
                    let art_w = trim_w + spec.bleed;
                    let art_h = trim_h + spec.bleed * 2.0;
                    let dpi = (w as f32 / art_w.max(0.1)).min(h as f32 / art_h.max(0.1));
                    if dpi >= 300.0 {
                        CoverCheck {
                            state: CheckState::Passed,
                            message: format!("Artwork is {dpi:.0} dpi at print size."),
                        }
                    } else {
                        CoverCheck {
                            state: CheckState::Warning,
                            message: format!(
                                "Artwork is {dpi:.0} dpi at print size; 300 dpi or more is best."
                            ),
                        }
                    }
                }
                _ => CoverCheck {
                    state: CheckState::Info,
                    message: "Artwork size could not be read.".into(),
                },
            },
        };

        // --- title fitting ---------------------------------------------
        let title_check = match self
            .cover_measurements
            .as_ref()
            .and_then(|measurements| measurements.title_fit())
        {
            None => measuring(),
            Some(fit) if fit.used_pt <= 0.0 => CoverCheck {
                state: CheckState::Warning,
                message: "Title doesn't fit on the cover. Shorten it or choose a smaller size."
                    .into(),
            },
            Some(fit) if fit.used_pt + 0.01 < fit.chosen_pt => CoverCheck {
                state: CheckState::Info,
                message: format!("Title shrunk to {:.0} pt to fit the cover.", fit.used_pt),
            },
            Some(_) => CoverCheck {
                state: CheckState::Passed,
                message: "Title fits at the chosen size.".into(),
            },
        };

        // --- blurb fit -------------------------------------------------
        let blurb_check = match self.cover_measurements.as_ref() {
            None => measuring(),
            Some(_) if self.cover_design.blurb.trim().is_empty() => CoverCheck {
                state: CheckState::NotApplicable,
                message: "No blurb yet.".into(),
            },
            Some(measurements) => {
                if nugget_export::blurb_overflows(&geometry, measurements) {
                    CoverCheck {
                        state: CheckState::Warning,
                        message: "Blurb is too long for the back cover.".into(),
                    }
                } else {
                    CoverCheck {
                        state: CheckState::Passed,
                        message: "Blurb fits above the barcode area.".into(),
                    }
                }
            }
        };

        // --- text contrast against the artwork -------------------------
        let contrast_check = match self.cover_art.as_ref() {
            None => CoverCheck {
                state: CheckState::NotApplicable,
                message: "No artwork; the chosen text colour is used.".into(),
            },
            Some(_) if self.cover_design.text_color_auto.unwrap_or(true) => CoverCheck {
                state: CheckState::Passed,
                message: "Auto text colour contrasts with the artwork.".into(),
            },
            Some(_) => match self.cover_art_analysis.as_ref() {
                Some(analysis) => {
                    let text = relative_luminance_u32(self.cover_design.text_color);
                    let title = contrast_ratio(text, relative_luminance_rgb(analysis.title_color));
                    let author =
                        contrast_ratio(text, relative_luminance_rgb(analysis.author_color));
                    if title < 3.0 {
                        CoverCheck {
                            state: CheckState::Warning,
                            message: "Title may be hard to read over the artwork.".into(),
                        }
                    } else if author < 3.0 {
                        CoverCheck {
                            state: CheckState::Warning,
                            message: "Author name may be hard to read over the artwork.".into(),
                        }
                    } else {
                        CoverCheck {
                            state: CheckState::Passed,
                            message: "Text contrasts with the artwork.".into(),
                        }
                    }
                }
                None => CoverCheck {
                    state: CheckState::Info,
                    message: "Measuring the artwork…".into(),
                },
            },
        };

        if matches!(self.cover_design.mode, CoverMode::MyFiles) {
            let na = |message: &str| CoverCheck {
                state: CheckState::NotApplicable,
                message: message.into(),
            };
            return CoverChecks {
                safe: na("Your own files are used for the wrap."),
                barcode: na("The barcode area is shown as a guide."),
                spine: na("The uploaded spine image is used as-is."),
                artwork: na("Your own artwork is used."),
                title: na("No designed title in this mode."),
                blurb: na("No designed blurb in this mode."),
                contrast: na("Text comes from your files."),
                files: self.own_files_check(trim_w, trim_h, spine, spec.bleed),
            };
        }

        CoverChecks {
            safe: safe_check,
            barcode: barcode_check,
            spine: spine_check,
            artwork: artwork_check,
            title: title_check,
            blurb: blurb_check,
            contrast: contrast_check,
            files: self.own_files_check(trim_w, trim_h, spine, spec.bleed),
        }
    }

    /// Prints-check result for "use my own files" mode. In the designed mode
    /// this is not applicable because there are no uploaded panels.
    fn own_files_check(&self, trim_w: f32, trim_h: f32, spine: f32, bleed: f32) -> CoverCheck {
        if !matches!(self.cover_design.mode, CoverMode::MyFiles) {
            return CoverCheck {
                state: CheckState::NotApplicable,
                message: "Designing in Nugget; no uploaded files.".into(),
            };
        }
        let dims = |art: &Option<CoverArt>| art.as_ref().and_then(|art| art.width.zip(art.height));
        let issues = nugget_export::own_file_issues(
            (trim_w, trim_h),
            spine,
            bleed,
            dims(&self.cover_own_front),
            dims(&self.cover_own_spine),
            dims(&self.cover_own_back),
            matches!(self.cover_design.barcode, BarcodeChoice::Printer),
        );
        if issues.is_empty() {
            return CoverCheck {
                state: CheckState::Passed,
                message: "Your images match the print size.".into(),
            };
        }
        let warning = issues
            .iter()
            .any(|issue| issue.severity == nugget_export::OwnIssueSeverity::Warning);
        CoverCheck {
            state: if warning {
                CheckState::Warning
            } else {
                CheckState::Info
            },
            message: issues
                .iter()
                .map(|issue| issue.message.clone())
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    pub(crate) fn cover_pages_ready(&self) -> bool {
        self.cover_pages > 0
    }

    pub(crate) fn cover_spine_width(&self) -> f32 {
        let pages = if self.cover_pages > 0 {
            self.cover_pages
        } else {
            self.cover_design.page_count.unwrap_or(0)
        };
        nugget_export::spine_width_for(
            pages.max(1),
            self.cover_design.paper.export_paper(),
            self.cover_design.printer.export_printer(),
        )
    }

    pub(crate) fn cover_spine_text_allowed(&self) -> bool {
        let pages = if self.cover_pages > 0 {
            self.cover_pages
        } else {
            self.cover_design.page_count.unwrap_or(0)
        };
        let spec = nugget_export::printer_spec(self.cover_design.printer.export_printer());
        let usable_pt = (self.cover_spine_width() - 2.0 * spec.spine_text_margin).max(0.0) * 72.0;
        pages >= spec.min_spine_pages && usable_pt >= 2.0
    }

    pub(crate) fn cover_min_spine_pages(&self) -> u32 {
        nugget_export::printer_spec(self.cover_design.printer.export_printer()).min_spine_pages
    }

    pub(crate) fn open_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let root = project.root().to_path_buf();
        let title = project.book.title.clone();
        let author = project.book.author.clone();
        let default_model = self.cover_default_model_id();
        let mut design = CoverDesign::load(&root).unwrap_or_else(|| {
            CoverDesign::for_book(
                &title,
                &project.book.subtitle,
                &author,
                TITLE_FONTS[0],
                &default_model,
            )
        });
        design.migrate();
        if design.subtitle.is_none() && !project.book.subtitle.is_empty() {
            design.subtitle = Some(project.book.subtitle.clone());
        }
        // Two variations is the default; a stored zero is never useful.
        if design.variations == 0 {
            design.variations = 2;
        }
        if !TITLE_FONTS.contains(&design.title_font.as_str()) {
            design.title_font = TITLE_FONTS[0].to_string();
        }

        // Load the saved history and the selected artwork.
        let mut history: Vec<HistoryArt> = design
            .history
            .iter()
            .filter_map(|record| {
                CoverDesign::read_image(&root, &record.file).map(|art| HistoryArt {
                    art,
                    file: record.file.clone(),
                    prompt: record.prompt.clone(),
                    style: record.style.unwrap_or(design.style),
                    model: record.model.clone(),
                    created: record.created,
                    ai: record.ai,
                })
            })
            .collect();
        if let Some(name) = design.artwork.clone()
            && let Some(art) = CoverDesign::read_image(&root, &name)
            && !history.iter().any(|entry| entry.file == name)
        {
            history.insert(
                0,
                HistoryArt {
                    art,
                    file: name,
                    prompt: design.prompt.clone(),
                    style: design.style,
                    model: design.model.clone(),
                    created: chrono::Utc::now().timestamp(),
                    ai: design.ai_generated,
                },
            );
        }
        history.truncate(HISTORY_LIMIT);
        let selected_index = design
            .artwork
            .as_ref()
            .and_then(|name| history.iter().position(|entry| &entry.file == name))
            .unwrap_or(0);
        let selected = history.get(selected_index).map(|entry| entry.art.clone());
        let barcode_art = design
            .barcode_image
            .as_deref()
            .and_then(|name| CoverDesign::read_image(&root, name));
        let photo_art = design
            .author_photo
            .as_deref()
            .and_then(|name| CoverDesign::read_image(&root, name));
        let own_front = design
            .own_front
            .as_deref()
            .and_then(|name| CoverDesign::read_image(&root, name));
        let own_spine = design
            .own_spine
            .as_deref()
            .and_then(|name| CoverDesign::read_image(&root, name));
        let own_back = design
            .own_back
            .as_deref()
            .and_then(|name| CoverDesign::read_image(&root, name));

        let pages = design.page_count.unwrap_or(0);
        self.cover_design = design;
        self.cover_art = selected;
        self.cover_own_front = own_front;
        self.cover_own_spine = own_spine;
        self.cover_own_back = own_back;
        self.cover_art_ai = history
            .get(selected_index)
            .map(|entry| entry.ai)
            .unwrap_or(false);
        self.cover_variations = history.clone();
        self.cover_latest = history.clone();
        self.cover_history = history;
        self.cover_selected = selected_index;
        self.cover_barcode_art = barcode_art;
        self.cover_photo_art = photo_art;
        self.cover_pages = pages;
        self.cover_pages_counting = pages == 0;
        self.cover_prompt_suggestions.clear();
        self.cover_prompt_running = false;
        self.cover_prompt_task = None;
        self.cover_draft_running = false;
        self.cover_draft_task = None;
        self.cover_blurb_ai = false;
        self.cover_show_history = false;
        self.cover_generating = false;
        self.cover_handle = None;
        self.cover_task = None;
        self.cover_status = "Ready".into();
        self.cover_prompt_status.clear();
        self.cover_draft_status.clear();
        self.cover_preview = None;
        self.cover_preview_prev = None;
        self.cover_art_analysis = None;
        self.cover_art_analysis_key.clear();
        self.cover_measurements = None;
        self.cover_preview_key.clear();
        self.cover_preview_token = self.cover_preview_token.wrapping_add(1);
        // Show the studio before filling the inputs so the single-line fields
        // consume their scroll-to-start on a frame where they are visible.
        self.route = Route::Cover;

        // Reuse the shared pagination cache. A saved or cached count keeps the
        // studio useful immediately; the count refreshes if the book changed.
        if let Some(pagination) = self.pagination.as_ref() {
            self.cover_pages = pagination.total as u32;
            self.cover_pages_counting = false;
        }
        self.start_pagination(cx);

        let prompt = self.cover_design.prompt.clone();
        self.cover_prompt
            .update(cx, |state, cx| state.set_value(prompt, window, cx));
        let author = self.cover_design.author.clone();
        self.cover_author_input
            .update(cx, |state, cx| state.set_value(author, window, cx));
        let subtitle = self.cover_design.subtitle.clone().unwrap_or_default();
        self.cover_subtitle_input
            .update(cx, |state, cx| state.set_value(subtitle, window, cx));
        let headline = self.cover_design.headline.clone();
        self.cover_headline_input
            .update(cx, |state, cx| state.set_value(headline, window, cx));
        let blurb = self.cover_design.blurb.clone();
        self.cover_blurb_input
            .update(cx, |state, cx| state.set_value(blurb, window, cx));
        let bio = self.cover_design.author_bio.clone();
        self.cover_bio_input
            .update(cx, |state, cx| state.set_value(bio, window, cx));
        let publisher = self.cover_design.publisher.clone();
        self.cover_publisher_input
            .update(cx, |state, cx| state.set_value(publisher, window, cx));

        let font = self.cover_design.title_font.clone();
        if let Some(index) = TITLE_FONTS.iter().position(|option| *option == font) {
            self.cover_font_select.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(index)), window, cx)
            });
        }
        let model = self.cover_design.model.clone();
        let models: Vec<ModelOption> = self
            .ai_config
            .providers
            .iter()
            .filter(|(_, provider)| matches!(provider.kind, ProviderKind::OpenAiImages))
            .map(|(id, provider)| ModelOption {
                id: id.clone(),
                name: provider.name.clone(),
                provider_id: id.clone(),
            })
            .collect();
        let model_index = models
            .iter()
            .position(|option| option.id == model)
            .map(IndexPath::new);
        self.cover_model_select.update(cx, |state, cx| {
            state.set_items(models, window, cx);
            state.set_selected_index(model_index, window, cx);
        });

        cx.notify();
    }

    pub(crate) fn back_to_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_cover(cx);
        self.route = Route::Project;
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn save_cover(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self
            .project
            .as_ref()
            .map(|project| project.root().to_path_buf())
        else {
            return;
        };
        // Selected artwork.
        if let Some(art) = self.cover_art.clone() {
            let name = self
                .cover_design
                .artwork
                .clone()
                .unwrap_or_else(|| format!("artwork.{}", art.extension));
            if let Err(err) = CoverDesign::write_image(&root, &name, art.bytes.as_slice()) {
                self.cover_status = format!("Couldn't save artwork: {err}");
            }
            self.cover_design.artwork = Some(name);
        } else {
            self.cover_design.artwork = None;
        }
        // History, newest first, capped.
        self.cover_history.truncate(HISTORY_LIMIT);
        let mut records = Vec::new();
        for entry in &self.cover_history {
            if let Err(err) =
                CoverDesign::write_image(&root, &entry.file, entry.art.bytes.as_slice())
            {
                self.cover_status = format!("Couldn't save artwork: {err}");
            }
            records.push(entry.record());
        }
        self.cover_design.history = records;
        // Barcode and author photo.
        if let Some(art) = &self.cover_barcode_art {
            let name = self
                .cover_design
                .barcode_image
                .clone()
                .unwrap_or_else(|| format!("barcode.{}", art.extension));
            if let Err(err) = CoverDesign::write_image(&root, &name, art.bytes.as_slice()) {
                self.cover_status = format!("Couldn't save barcode: {err}");
            }
            self.cover_design.barcode_image = Some(name);
        } else {
            self.cover_design.barcode_image = None;
        }
        if let Some(art) = &self.cover_photo_art {
            let name = self
                .cover_design
                .author_photo
                .clone()
                .unwrap_or_else(|| format!("author.{}", art.extension));
            if let Err(err) = CoverDesign::write_image(&root, &name, art.bytes.as_slice()) {
                self.cover_status = format!("Couldn't save author photo: {err}");
            }
            self.cover_design.author_photo = Some(name);
        } else {
            self.cover_design.author_photo = None;
        }
        if self.cover_pages > 0 {
            self.cover_design.page_count = Some(self.cover_pages);
        }
        self.cover_design.ai_generated = self.cover_history.iter().any(|entry| entry.ai);
        if let Err(err) = self.cover_design.save(&root) {
            self.cover_status = format!("Couldn't save the cover: {err}");
        }
        cx.notify();
    }

    pub(crate) fn select_cover_variation(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.cover_variations.get(index).cloned() {
            self.cover_art = Some(entry.art.clone());
            self.cover_design.artwork = Some(entry.file.clone());
            self.cover_selected = index;
            self.cover_art_ai = entry.ai;
            cx.notify();
        }
    }

    fn cover_writing_provider(&self, cx: &App) -> Option<ProviderConfig> {
        // Follow the provider the author picked in the workspace header, not
        // whichever text provider happens to come first in the config.
        if let Some(id) = self.assistant.read(cx).selected_provider_id()
            && let Some(config) = self.ai_config.providers.get(&id)
        {
            return Some(config.clone());
        }
        self.ai_config
            .default_text_provider()
            .ok()
            .map(|(_, config)| config.clone())
    }

    pub(crate) fn cover_writing_available(&self, cx: &App) -> bool {
        self.cover_writing_provider(cx).is_some()
    }

    fn cover_text_context(&self) -> (String, String, String, String) {
        let Some(project) = self.project.as_ref() else {
            return (String::new(), String::new(), String::new(), String::new());
        };
        let outline = project
            .outline()
            .into_iter()
            .map(|(_, node)| node.title.clone())
            .take(40)
            .collect::<Vec<_>>()
            .join(", ");
        (
            project.book.title.clone(),
            project.book.subtitle.clone(),
            project.template.name.clone(),
            format!("{}\nOutline: {outline}", project.book.description),
        )
    }

    /// Shows a message under the "Suggest prompts" action and clears it after
    /// a few seconds. The token stops an older timer clearing a newer message.
    fn show_cover_prompt_status(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.cover_prompt_status = message.into();
        self.cover_prompt_status_token = self.cover_prompt_status_token.wrapping_add(1);
        let token = self.cover_prompt_status_token;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COVER_STATUS_TIMEOUT).await;
            let _ = this.update(cx, |app, cx| {
                if app.cover_prompt_status_token == token {
                    app.cover_prompt_status.clear();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_cover_draft_status(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.cover_draft_status = message.into();
        self.cover_draft_status_token = self.cover_draft_status_token.wrapping_add(1);
        let token = self.cover_draft_status_token;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COVER_STATUS_TIMEOUT).await;
            let _ = this.update(cx, |app, cx| {
                if app.cover_draft_status_token == token {
                    app.cover_draft_status.clear();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn suggest_cover_prompt(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.cover_prompt_running {
            return;
        }
        self.cover_prompt_status.clear();
        let Some(config) = self.cover_writing_provider(cx) else {
            self.show_cover_prompt_status("Add an AI provider in Settings first.", cx);
            return;
        };
        let key = match self.secrets.get(&config.key_name) {
            Ok(key) => key,
            Err(_) => {
                self.show_cover_prompt_status(
                    format!("Add your {} API key in Settings.", config.name),
                    cx,
                );
                return;
            }
        };
        let provider = match text_provider(&config, key) {
            Ok(provider) => provider,
            Err(err) => {
                self.show_cover_prompt_status(err.to_string(), cx);
                return;
            }
        };
        let (title, subtitle, genre, synopsis) = self.cover_text_context();
        let system = "You suggest concise book-cover artwork prompts. Return exactly three short prompts, one per line, no numbering, no commentary. Each prompt should describe mood, imagery and colours, not typography.";
        let user =
            format!("Title: {title}\nSubtitle: {subtitle}\nGenre: {genre}\nSynopsis: {synopsis}");
        let request = nugget_ai::ChatRequest::new(system, user);
        let sent = request.chars();
        let provider_label = config.name.clone();
        let model = config.model.clone();
        self.cover_prompt_running = true;
        self.cover_prompt_suggestions.clear();
        let (rx, _handle) = self.runtime.stream(provider, request);
        self.cover_prompt_task = Some(cx.spawn(async move |this, cx| {
            let mut text = String::new();
            let mut failure = None;
            while let Ok(event) = rx.recv_async().await {
                match event {
                    AiEvent::Delta(delta) => text.push_str(&delta),
                    AiEvent::Done { .. } => break,
                    AiEvent::Failed(err) => {
                        failure = Some(err.to_string());
                        break;
                    }
                }
            }
            let _ = this.update(cx, |app, cx| {
                app.cover_prompt_running = false;
                let cleaned: Vec<String> = text
                    .lines()
                    .map(|line| {
                        line.trim()
                            .trim_start_matches(|c: char| {
                                c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | ' ')
                            })
                            .trim()
                            .to_string()
                    })
                    .filter(|line| line.len() > 8)
                    .take(3)
                    .collect();
                if let Some(err) = failure {
                    app.show_cover_prompt_status(format!("Prompt suggestions failed: {err}"), cx);
                } else if cleaned.is_empty() {
                    app.show_cover_prompt_status("The model returned no prompts.", cx);
                } else {
                    app.cover_prompt_suggestions = cleaned;
                }
                app.log_cover_text(
                    "cover_prompts",
                    &provider_label,
                    &model,
                    sent,
                    text.chars().count(),
                );
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn draft_cover_blurb(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cover_draft_running {
            return;
        }
        self.cover_draft_status.clear();
        let missing_synopsis = self
            .project
            .as_ref()
            .map(|project| project.book.description.trim().is_empty())
            .unwrap_or(true);
        if missing_synopsis {
            self.show_cover_draft_status(
                "Add a synopsis to your book first, then draft a blurb.",
                cx,
            );
            return;
        }
        let Some(config) = self.cover_writing_provider(cx) else {
            self.show_cover_draft_status("Add an AI provider in Settings first.", cx);
            return;
        };
        let key = match self.secrets.get(&config.key_name) {
            Ok(key) => key,
            Err(_) => {
                self.show_cover_draft_status(
                    format!("Add your {} API key in Settings.", config.name),
                    cx,
                );
                return;
            }
        };
        let provider = match text_provider(&config, key) {
            Ok(provider) => provider,
            Err(err) => {
                self.show_cover_draft_status(err.to_string(), cx);
                return;
            }
        };
        let (title, subtitle, genre, synopsis) = self.cover_text_context();
        let system = "You write back-cover copy. Use plain, warm English. Never invent facts or make claims that are not in the synopsis. Return two sections exactly: a line starting HEADLINE: with at most 15 words, then a line starting BLURB: with 80 to 150 words.";
        let user =
            format!("Title: {title}\nSubtitle: {subtitle}\nGenre: {genre}\nSynopsis: {synopsis}");
        let request = nugget_ai::ChatRequest::new(system, user);
        let sent = request.chars();
        let provider_label = config.name.clone();
        let model = config.model.clone();
        self.cover_draft_running = true;
        let (rx, _handle) = self.runtime.stream(provider, request);
        self.cover_draft_task = Some(cx.spawn_in(window, async move |this, cx| {
            let mut text = String::new();
            let mut failure = None;
            while let Ok(event) = rx.recv_async().await {
                match event {
                    AiEvent::Delta(delta) => text.push_str(&delta),
                    AiEvent::Done { .. } => break,
                    AiEvent::Failed(err) => {
                        failure = Some(err.to_string());
                        break;
                    }
                }
            }
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |app, cx| {
                    app.cover_draft_running = false;
                    let (headline, blurb) = parse_draft(&text);
                    if let Some(err) = failure {
                        app.show_cover_draft_status(format!("Draft failed: {err}"), cx);
                    } else if headline.is_empty() && blurb.is_empty() {
                        app.show_cover_draft_status("The model returned no draft.", cx);
                    } else {
                        if !headline.is_empty() {
                            app.cover_design.headline = headline.clone();
                            app.cover_headline_input
                                .update(cx, |input, cx| input.set_value(headline, window, cx));
                        }
                        if !blurb.is_empty() {
                            app.cover_design.blurb = blurb.clone();
                            app.cover_blurb_input
                                .update(cx, |input, cx| input.set_value(blurb, window, cx));
                        }
                        app.cover_blurb_ai = true;
                        app.cover_draft_status.clear();
                    }
                    app.log_cover_text(
                        "cover_blurb",
                        &provider_label,
                        &model,
                        sent,
                        text.chars().count(),
                    );
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn generate_cover_variations(&mut self, cx: &mut Context<Self>) {
        if self.cover_generating {
            return;
        }
        let prompt = self.cover_prompt.read(cx).text().to_string();
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            self.cover_status = "Describe the artwork first.".into();
            cx.notify();
            return;
        }
        let Some((_, config)) = self.cover_image_provider() else {
            self.cover_status = "Add an image provider in Settings first.".into();
            cx.notify();
            return;
        };
        let key = match self.secrets.get(&config.key_name) {
            Ok(key) => key,
            Err(_) => {
                self.cover_status = format!("Add your {} API key in Settings.", config.name);
                cx.notify();
                return;
            }
        };
        let provider = match image_provider(&config, key) {
            Ok(provider) => provider,
            Err(err) => {
                self.cover_status = err.to_string();
                cx.notify();
                return;
            }
        };

        let style = self.cover_design.style;
        let style_hint = style.prompt();
        let palette = format!(
            "#{:06X} and #{:06X}",
            self.cover_design.bg_color, self.cover_design.text_color
        );
        let request_prompt = format!(
            "Book cover artwork, portrait orientation, no text or lettering. {prompt}. \
             Style: {style_hint}. Build the palette around {palette}."
        );
        let provider_label = provider.name().to_string();
        let model = config.model.clone();
        // Pick the provider's portrait size closest to the front artwork area
        // (trim plus bleed) at the current trim size.
        let size = closest_portrait_size(&model, self.cover_artwork_ratio());
        let sent_chars = request_prompt.chars().count();
        self.cover_generating = true;
        self.cover_status = format!("Generating with {provider_label}…");
        let (rx, handle) = self.runtime.generate_images(
            provider,
            ImageRequest {
                prompt: request_prompt.clone(),
                size: size.into(),
                count: self.cover_design.variations.clamp(1, 4) as u8,
            },
        );
        self.cover_handle = Some(handle);
        self.cover_task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    match event {
                        ImageEvent::Done(images) => {
                            let received: usize = images.iter().map(|bytes| bytes.len()).sum();
                            app.cover_generating = false;
                            let stamp = chrono::Utc::now().timestamp();
                            let mut batch = Vec::new();
                            for (index, bytes) in images.into_iter().enumerate() {
                                if let Some(art) = CoverArt::from_bytes(bytes) {
                                    batch.push(HistoryArt {
                                        file: format!("art-{stamp}-{index}.{}", art.extension),
                                        art,
                                        prompt: prompt.clone(),
                                        style,
                                        model: model.clone(),
                                        created: stamp,
                                        ai: true,
                                    });
                                }
                            }
                            if let Some(root) = app
                                .project
                                .as_ref()
                                .map(|project| project.root().to_path_buf())
                            {
                                for entry in &batch {
                                    let _ = CoverDesign::write_image(
                                        &root,
                                        &entry.file,
                                        entry.art.bytes.as_slice(),
                                    );
                                }
                            }
                            app.cover_history.splice(0..0, batch.iter().cloned());
                            app.cover_history.truncate(HISTORY_LIMIT);
                            app.cover_variations = batch.clone();
                            app.cover_latest = batch.clone();
                            app.cover_show_history = false;
                            app.cover_selected = 0;
                            app.cover_art = batch.first().map(|entry| entry.art.clone());
                            app.cover_art_ai = !batch.is_empty();
                            if let Some(first) = batch.first() {
                                app.cover_design.artwork = Some(first.file.clone());
                            }
                            app.cover_design.ai_generated = true;
                            app.cover_status = format!("{} variations ready.", batch.len());
                            app.log_cover_generation(&provider_label, &model, sent_chars, received);
                        }
                        ImageEvent::Failed(err) => {
                            app.cover_generating = false;
                            app.cover_status = format!("Generation failed: {err}");
                        }
                    }
                    cx.notify();
                });
            }
        }));
        cx.notify();
    }

    fn log_cover_generation(
        &self,
        provider: &str,
        model: &str,
        chars_sent: usize,
        chars_received: usize,
    ) {
        self.log_cover_text("cover_art", provider, model, chars_sent, chars_received);
    }

    fn log_cover_text(
        &self,
        action: &str,
        provider: &str,
        model: &str,
        chars_sent: usize,
        chars_received: usize,
    ) {
        let Some(root) = self
            .project
            .as_ref()
            .map(|project| project.root().to_path_buf())
        else {
            return;
        };
        let entry = AiLogEntry {
            at: chrono::Utc::now(),
            node: None,
            action: action.to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
            chars_sent,
            chars_received,
            applied: true,
        };
        if let Err(err) = AiLog::at(&root).append(&entry) {
            tracing::warn!("couldn't write the AI-use log: {err}");
        }
    }

    pub(crate) fn upload_cover_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose cover artwork".into()),
        });
        self.cover_handle = None;
        self.cover_generating = false;
        let prompt = self.cover_design.prompt.clone();
        let style = self.cover_design.style;
        let model = self.cover_design.model.clone();
        self.cover_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if let Some(path) = picked {
                        match std::fs::read(&path) {
                            Ok(bytes) => match CoverArt::from_bytes(bytes) {
                                Some(art) => {
                                    let file = format!(
                                        "art-{}-0.{}",
                                        chrono::Utc::now().timestamp(),
                                        art.extension
                                    );
                                    let entry = HistoryArt {
                                        art,
                                        file,
                                        prompt: prompt.clone(),
                                        style,
                                        model: model.clone(),
                                        created: chrono::Utc::now().timestamp(),
                                        ai: false,
                                    };
                                    if let Some(root) = app
                                        .project
                                        .as_ref()
                                        .map(|project| project.root().to_path_buf())
                                    {
                                        let _ = CoverDesign::write_image(
                                            &root,
                                            &entry.file,
                                            entry.art.bytes.as_slice(),
                                        );
                                    }
                                    app.cover_art = Some(entry.art.clone());
                                    app.cover_design.artwork = Some(entry.file.clone());
                                    app.cover_variations = vec![entry.clone()];
                                    app.cover_latest = vec![entry.clone()];
                                    app.cover_show_history = false;
                                    app.cover_history.splice(0..0, [entry]);
                                    app.cover_history.truncate(HISTORY_LIMIT);
                                    app.cover_selected = 0;
                                    app.cover_art_ai = false;
                                    app.cover_status = "Artwork loaded.".into();
                                }
                                None => {
                                    app.cover_status =
                                        "That file isn't a PNG, JPEG, WebP, GIF or SVG.".into();
                                }
                            },
                            Err(err) => {
                                app.cover_status = format!("Couldn't read that image: {err}")
                            }
                        }
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn upload_cover_barcode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a barcode (PNG or SVG)".into()),
        });
        self.cover_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if let Some(path) = picked {
                        match std::fs::read(&path) {
                            Ok(bytes) => match CoverArt::from_bytes(bytes) {
                                Some(art) => {
                                    let name = format!("barcode.{}", art.extension);
                                    if let Some(root) = app
                                        .project
                                        .as_ref()
                                        .map(|project| project.root().to_path_buf())
                                    {
                                        let _ = CoverDesign::write_image(
                                            &root,
                                            &name,
                                            art.bytes.as_slice(),
                                        );
                                    }
                                    app.cover_barcode_art = Some(art);
                                    app.cover_design.barcode_image = Some(name);
                                    app.cover_design.barcode = BarcodeChoice::Upload;
                                    app.cover_status = "Barcode loaded.".into();
                                }
                                None => {
                                    app.cover_status = "That file isn't a PNG, JPEG or SVG.".into();
                                }
                            },
                            Err(err) => {
                                app.cover_status = format!("Couldn't read that image: {err}")
                            }
                        }
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn upload_cover_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an author photo (PNG or JPEG)".into()),
        });
        self.cover_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if let Some(path) = picked {
                        match std::fs::read(&path) {
                            Ok(bytes) => match CoverArt::from_bytes(bytes) {
                                Some(art) => {
                                    let name = format!("author.{}", art.extension);
                                    if let Some(root) = app
                                        .project
                                        .as_ref()
                                        .map(|project| project.root().to_path_buf())
                                    {
                                        let _ = CoverDesign::write_image(
                                            &root,
                                            &name,
                                            art.bytes.as_slice(),
                                        );
                                    }
                                    app.cover_photo_art = Some(art);
                                    app.cover_design.author_photo = Some(name);
                                    app.cover_status = "Author photo loaded.".into();
                                }
                                None => {
                                    app.cover_status = "That file isn't a PNG or JPEG.".into();
                                }
                            },
                            Err(err) => {
                                app.cover_status = format!("Couldn't read that image: {err}")
                            }
                        }
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn remove_cover_photo(&mut self, cx: &mut Context<Self>) {
        self.cover_photo_art = None;
        self.cover_design.author_photo = None;
        cx.notify();
    }

    pub(crate) fn remove_cover_barcode(&mut self, cx: &mut Context<Self>) {
        self.cover_barcode_art = None;
        self.cover_design.barcode_image = None;
        cx.notify();
    }

    /// Uploads one panel for "use my own files" mode: `0` front, `1` spine,
    /// `2` back. Only PNG and JPEG are accepted, and the file is copied into
    /// the project's cover folder.
    pub(crate) fn upload_cover_own(
        &mut self,
        part: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (label, prompt) = match part {
            0 => ("front", "Choose a front cover image (PNG or JPEG)"),
            1 => ("spine", "Choose a spine image (PNG or JPEG)"),
            _ => ("back", "Choose a back cover image (PNG or JPEG)"),
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        self.cover_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    if let Some(path) = picked {
                        match std::fs::read(&path) {
                            Ok(bytes) => match CoverArt::from_bytes(bytes) {
                                Some(art) if matches!(art.extension, "png" | "jpg") => {
                                    let name = format!("own-{label}.{}", art.extension);
                                    if let Some(root) = app
                                        .project
                                        .as_ref()
                                        .map(|project| project.root().to_path_buf())
                                    {
                                        let _ = CoverDesign::write_image(
                                            &root,
                                            &name,
                                            art.bytes.as_slice(),
                                        );
                                    }
                                    match part {
                                        0 => {
                                            app.cover_own_front = Some(art);
                                            app.cover_design.own_front = Some(name);
                                        }
                                        1 => {
                                            app.cover_own_spine = Some(art);
                                            app.cover_design.own_spine = Some(name);
                                        }
                                        _ => {
                                            app.cover_own_back = Some(art);
                                            app.cover_design.own_back = Some(name);
                                        }
                                    }
                                    app.cover_status = format!("{label} image loaded.");
                                }
                                Some(_) => {
                                    app.cover_status =
                                        "Use a PNG or JPEG for your own cover files.".into();
                                }
                                None => {
                                    app.cover_status =
                                        "Use a PNG or JPEG for your own cover files.".into();
                                }
                            },
                            Err(err) => {
                                app.cover_status = format!("Couldn't read that image: {err}")
                            }
                        }
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn remove_cover_own(&mut self, part: usize, cx: &mut Context<Self>) {
        match part {
            0 => {
                self.cover_own_front = None;
                self.cover_design.own_front = None;
            }
            1 => {
                self.cover_own_spine = None;
                self.cover_design.own_spine = None;
            }
            _ => {
                self.cover_own_back = None;
                self.cover_design.own_back = None;
            }
        }
        cx.notify();
    }

    pub(crate) fn export_cover_ebook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(options) = self.cover_options(false) else {
            return;
        };
        let ai = options.ai_generated;
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for the ebook cover".into()),
        });
        self.export_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let Some(directory) = picked else {
                return;
            };
            let jpeg = cx
                .background_executor()
                .spawn(async move { nugget_export::cover_front_jpeg(&options, 2560) })
                .await;
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    match jpeg {
                        Ok(bytes) => {
                            let path = directory.join("cover.jpg");
                            match std::fs::write(&path, bytes) {
                                Ok(()) => {
                                    app.cover_status = if ai {
                                        format!(
                                            "Saved {} · most stores ask you to declare AI-generated covers",
                                            path.display()
                                        )
                                    } else {
                                        format!("Saved {}", path.display())
                                    };
                                    cx.reveal_path(&path);
                                }
                                Err(err) => app.cover_status = format!("Couldn't export: {err}"),
                            }
                        }
                        Err(err) => app.cover_status = format!("Export failed: {err}"),
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn export_cover_print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(options) = self.cover_options(false) else {
            return;
        };
        let ai = options.ai_generated;
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for the print cover".into()),
        });
        self.export_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let Some(directory) = picked else {
                return;
            };
            let pdf = cx
                .background_executor()
                .spawn(async move { nugget_export::to_cover_pdf(&options) })
                .await;
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    match pdf {
                        Ok(bytes) => {
                            let path = directory.join("cover.pdf");
                            match std::fs::write(&path, bytes) {
                                Ok(()) => {
                                    app.cover_status = if ai {
                                        format!(
                                            "Saved {} · most stores ask you to declare AI-generated covers",
                                            path.display()
                                        )
                                    } else {
                                        format!("Saved {}", path.display())
                                    };
                                    cx.reveal_path(&path);
                                }
                                Err(err) => app.cover_status = format!("Couldn't export: {err}"),
                            }
                        }
                        Err(err) => app.cover_status = format!("Export failed: {err}"),
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    pub(crate) fn set_new_template(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Keep this template's changed ticks, so switching back restores them.
        if self.new_matter_edited {
            self.new_matter_by_template
                .insert(self.new_template.clone(), self.new_matter.clone());
        }
        self.new_template = id.to_string();
        if let Ok(template) = Template::by_id(id) {
            match self.new_matter_by_template.get(id) {
                Some(choice) => {
                    self.new_matter = choice.clone();
                    self.new_matter_edited = true;
                }
                None => {
                    self.new_matter = nugget_core::MatterChoice::from_defaults(&template.matter);
                    self.new_matter_edited = false;
                }
            }
            // Each script template has its own formats; keep the choice if
            // it belongs to this template, otherwise start from the first.
            let formats = nugget_core::formats_for(id);
            if !formats.iter().any(|format| format.id == self.new_format) {
                self.new_format = formats
                    .first()
                    .map(|format| format.id.to_string())
                    .unwrap_or_default();
            }
            let target = nugget_core::format_target(id, &self.new_format)
                .unwrap_or(template.default_target_words);
            let text = if target > 0 {
                util::format_count(target)
            } else {
                String::new()
            };
            self.new_target_input
                .update(cx, |input, cx| input.set_value(text, window, cx));
            let (title, author) = if template.is_script() {
                ("The script's title", "Your name")
            } else {
                ("The book's title", "Pen name")
            };
            self.new_title_input
                .update(cx, |input, cx| input.set_placeholder(title, window, cx));
            self.new_author_input
                .update(cx, |input, cx| input.set_placeholder(author, window, cx));
        }
        cx.notify();
    }

    /// Ticks or unticks a written page on the New book screen.
    pub(crate) fn toggle_new_matter(
        &mut self,
        page: nugget_core::MatterPage,
        cx: &mut Context<Self>,
    ) {
        self.new_matter.toggle(page);
        self.new_matter_edited = true;
        cx.notify();
    }

    /// Puts back the current template's ticks.
    pub(crate) fn reset_new_matter(&mut self, cx: &mut Context<Self>) {
        self.new_matter_by_template.remove(&self.new_template);
        if let Ok(template) = Template::by_id(&self.new_template) {
            self.new_matter = nugget_core::MatterChoice::from_defaults(&template.matter);
        }
        self.new_matter_edited = false;
        cx.notify();
    }

    /// Picks the script format, which also sets the target (pages or
    /// minutes).
    pub(crate) fn set_new_format(
        &mut self,
        format: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_format = format.to_string();
        if let Some(target) = nugget_core::format_target(&self.new_template, format) {
            self.new_target_input.update(cx, |input, cx| {
                input.set_value(target.to_string(), window, cx)
            });
        }
        cx.notify();
    }

    /// Asks for a file and imports it as a new project.
    pub(crate) fn import_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        self.open_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let Some(path) = picked else {
                return;
            };
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |app, cx| app.import_file(&path, window, cx));
            });
        }));
    }

    /// Imports `path` into a new project. Books and audio/video scripts use
    /// the card picked on the New project screen; screenplay files make a
    /// screenplay.
    pub(crate) fn import_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let imported = match nugget_export::read_import(path, &self.new_template) {
            Ok(imported) => imported,
            Err(err) => {
                self.route = Route::NewProject;
                self.notice = Some(format!("Couldn't import {}: {err}", file_label(path)).into());
                cx.notify();
                return;
            }
        };
        let author = self
            .new_author_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        let dir = crate::paths::documents_dir().join("Nugget");
        let destination = unique_project_path(&dir, &imported.title);
        match imported.into_project(&destination, &author) {
            Ok(project) => {
                self.notice = None;
                self.open_project_object(project, window, cx);
                self.editor
                    .update(cx, |editor, cx| editor.focus(window, cx));
            }
            Err(err) => {
                self.route = Route::NewProject;
                self.notice = Some(format!("Couldn't import {}: {err}", file_label(path)).into());
                cx.notify();
            }
        }
    }

    pub(crate) fn create_project_from_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .new_title_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        let author = self
            .new_author_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        let target = self.new_target_input.read(cx).text().to_string();
        if title.is_empty() {
            self.notice = Some("Give your book a title first.".into());
            cx.notify();
            return;
        }
        if author.is_empty() {
            self.notice = Some("Add an author or pen name first.".into());
            cx.notify();
            return;
        }
        let dir = crate::paths::documents_dir().join("Nugget");
        let path = unique_project_path(&dir, &title);
        match Project::create(
            &path,
            CreateOptions {
                title,
                author,
                template: self.new_template.clone(),
                use_parts: self.new_use_parts,
                matter: Some(self.new_matter.clone()),
                format: nugget_core::is_script(&self.new_template).then(|| self.new_format.clone()),
            },
        ) {
            Ok(mut project) => {
                let words = target
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<u32>()
                    .ok()
                    .filter(|words| *words > 0);
                if let Some(words) = words {
                    project.book.target_words = words;
                    let _ = project.save();
                }
                self.new_title_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.new_author_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                let default_target =
                    nugget_core::format_target(&self.new_template, &self.new_format)
                        .or_else(|| {
                            Template::by_id(&self.new_template)
                                .map(|template| template.default_target_words)
                                .ok()
                        })
                        .unwrap_or(0);
                let target_text = if default_target > 0 {
                    util::format_count(default_target)
                } else {
                    String::new()
                };
                self.new_target_input
                    .update(cx, |input, cx| input.set_value(target_text, window, cx));
                self.new_matter_edited = false;
                self.new_matter_by_template.clear();
                self.new_pages_open = false;
                if let Ok(template) = Template::by_id(&self.new_template) {
                    self.new_matter = nugget_core::MatterChoice::from_defaults(&template.matter);
                }
                self.open_project_object(project, window, cx);
                self.editor
                    .update(cx, |editor, cx| editor.focus(window, cx));
            }
            Err(err) => {
                self.notice = Some(format!("Couldn't create the book: {err}").into());
                cx.notify();
            }
        }
    }

    // ------------------------------------------------------------ documents

    pub(crate) fn move_node(&mut self, id: Ulid, delta: isize, cx: &mut Context<Self>) {
        let Some(project) = self.project.as_mut() else {
            return;
        };
        let Some((parent, index, _)) = locate(&project.book.nodes, id, None) else {
            return;
        };
        let target = (index as isize + delta).max(0) as usize;
        if target == index {
            return;
        }
        if project.move_node(id, parent, target).is_ok() {
            cx.notify();
        }
    }

    /// Drops `dragged` where `target` sits, keeping the target's parent.
    pub(crate) fn move_node_onto(&mut self, dragged: Ulid, target: Ulid, cx: &mut Context<Self>) {
        if dragged == target {
            return;
        }
        let Some(project) = self.project.as_mut() else {
            return;
        };
        let Some((from_parent, from_index, _)) = locate(&project.book.nodes, dragged, None) else {
            return;
        };
        let Some((to_parent, to_index, _)) = locate(&project.book.nodes, target, None) else {
            return;
        };
        // Removing the dragged node shifts later siblings left by one.
        let at = if from_parent == to_parent && from_index < to_index {
            to_index - 1
        } else {
            to_index
        };
        if project.move_node(dragged, to_parent, at).is_ok() {
            cx.notify();
        }
    }

    pub(crate) fn open_node(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        if self.current == Some(id) {
            return;
        }
        if self.save_task.is_some() {
            self.save_now(cx);
        }
        self.load_node_doc(id, cx);
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn load_node_doc(&mut self, id: Ulid, cx: &mut Context<Self>) {
        let result = match self.project.as_ref() {
            Some(project) => project.load_doc(id),
            None => return,
        };
        match result {
            Ok(mut doc) => {
                // Older chapters stored table cells with `|`; move them to tabs
                // once, when the chapter opens.
                let _ = doc.migrate_pipe_tables();
                let root = self
                    .project
                    .as_ref()
                    .map(|project| project.root().to_path_buf());
                self.current = Some(id);
                self.loading_doc = true;
                self.editor.update(cx, |editor, cx| {
                    if let Some(root) = root {
                        editor.set_project_root(root);
                    }
                    editor.set_doc(doc, cx)
                });
                self.loading_doc = false;
                self.proofread = None;
                self.assistant
                    .update(cx, |assistant, cx| assistant.cancel_proofread(cx));
                self.editor.update(cx, |editor, cx| {
                    editor.set_corrections(Vec::new(), cx);
                    editor.set_narration_highlight(None, gpui::transparent_black(), cx);
                });
                self.refresh_context();
                self.sync_page_margins(cx);
            }
            Err(err) => {
                self.status = format!("Couldn't open: {err}").into();
            }
        }
    }

    pub(crate) fn refresh_context(&mut self) {
        let mut ctx = self.context.borrow_mut();
        ctx.root = self
            .project
            .as_ref()
            .map(|project| project.root().to_path_buf())
            .unwrap_or_default();
        ctx.book_title = self
            .project
            .as_ref()
            .map(|project| project.book.title.clone())
            .unwrap_or_default();
        ctx.template = self
            .project
            .as_ref()
            .map(|project| project.template.id.clone())
            .unwrap_or_default();
        ctx.outline = self
            .project
            .as_ref()
            .map(|project| {
                project
                    .outline()
                    .into_iter()
                    .map(|(depth, node)| format!("{}- {}", "  ".repeat(depth), node.title))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        ctx.node = None;
        ctx.node_title.clear();
        ctx.synopsis.clear();
        if let Some(node) = self
            .current
            .and_then(|id| self.project.as_ref().and_then(|project| project.node(id)))
        {
            ctx.node = Some(node.id);
            ctx.node_title = node.title.clone();
            ctx.synopsis = node.synopsis.clone();
        }
    }

    // ----------------------------------------------------------- pagination

    /// Schedules a print-page count two seconds after the last edit. Each call
    /// replaces the pending timer, so fast typing never typesets.
    fn schedule_pagination(&mut self, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self.pagination_counting = true;
        self.sync_page_margins(cx);
        self.pagination_debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAGINATION_DELAY).await;
            let _ = this.update(cx, |app, cx| app.start_pagination(cx));
        }));
        cx.notify();
    }

    /// Typesets once and caches the total and per-section page ranges. The
    /// cover studio reads the same cache instead of typesetting again. The
    /// manuscript is built and typeset off the UI thread.
    fn start_pagination(&mut self, cx: &mut Context<Self>) {
        self.pagination_debounce = None;
        if self.project.is_none() {
            return;
        }
        self.save_now(cx);
        let Some(project) = self.project.clone() else {
            return;
        };

        self.pagination_counting = true;
        self.cover_pages_counting = true;
        self.sync_page_margins(cx);
        self.pagination_token = self.pagination_token.wrapping_add(1);
        let token = self.pagination_token;
        self.pagination_task = Some(cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    let manuscript = nugget_export::Manuscript::from_project_with_tags(
                        &project,
                        TagExportMode::Remove,
                    )
                    .ok()?;
                    let options =
                        nugget_export::PdfOptions::from_template(&project.template.export);
                    let key = pagination_key(&manuscript, &options);
                    Some((key, manuscript, options))
                })
                .await;
            let Some((key, manuscript, options)) = prepared else {
                let _ = this.update(cx, |app, cx| {
                    if app.pagination_token == token {
                        app.pagination_counting = false;
                        app.cover_pages_counting = false;
                        app.sync_page_margins(cx);
                        cx.notify();
                    }
                });
                return;
            };

            let proceed = this
                .update(cx, |app, cx| {
                    if app.pagination_token != token {
                        return false;
                    }
                    if app.pagination_key == key && app.pagination.is_some() {
                        app.pagination_counting = false;
                        app.cover_pages_counting = false;
                        if let Some(pagination) = app.pagination.as_ref() {
                            app.cover_pages = pagination.total as u32;
                        }
                        app.sync_page_margins(cx);
                        cx.notify();
                        return false;
                    }
                    app.pagination_key = key;
                    true
                })
                .unwrap_or(false);
            if !proceed {
                return;
            }

            let result = cx
                .background_executor()
                .spawn(async move { nugget_export::manuscript_pagination(&manuscript, &options) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.pagination_token != token {
                    return;
                }
                if let Ok(pagination) = result {
                    app.cover_pages = pagination.total as u32;
                    app.cover_design.page_count = Some(pagination.total as u32);
                    app.pagination = Some(Rc::new(pagination));
                }
                app.pagination_counting = false;
                app.cover_pages_counting = false;
                app.sync_page_margins(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The book's total printed pages and the tooltip describing the trim.
    pub(crate) fn book_page_info(&self) -> (String, Option<String>) {
        let Some(project) = self.project.as_ref() else {
            return (String::new(), None);
        };
        if project.template.id == nugget_core::AUDIO_VIDEO {
            return (
                format!("about {}", util::runtime_label(project.total_words())),
                Some(format!(
                    "Read at {} words a minute",
                    nugget_core::SPOKEN_WORDS_PER_MINUTE
                )),
            );
        }
        let Some(pagination) = self.pagination.as_ref() else {
            return (String::new(), None);
        };
        let (trim_w, trim_h) = project.template.export.trim_inches();
        let trim = format_trim(trim_w, trim_h);
        if project.template.id == "screenplay" {
            // The title page is not counted, so the first script page is 1.
            let pages = pagination.total.saturating_sub(1).max(1) as u32;
            let label = page_label(pages, self.pagination_counting);
            return (
                label,
                Some("Title page not counted. One page is about one minute on screen.".into()),
            );
        }
        let label = page_label(pagination.total as u32, self.pagination_counting);
        let tooltip = format!("{} printed pages at {}", pagination.total, trim);
        (label, Some(tooltip))
    }

    /// Hands the current chapter's paragraph pages to the editor, which draws
    /// the fixed page indicator and the page-start markers in its left margin.
    pub(crate) fn sync_page_margins(&mut self, cx: &mut Context<Self>) {
        let (numbers, show_markers, hidden) = match self.project.as_ref() {
            Some(project) => {
                let audio_video = project.template.id == nugget_core::AUDIO_VIDEO;
                let screenplay = project.template.id == "screenplay";
                let index = self
                    .current
                    .and_then(|id| project.outline().iter().position(|(_, node)| node.id == id));
                // Audio and video are measured in minutes, so their gutter has
                // no print-page markers at all.
                let numbers = if audio_video {
                    None
                } else {
                    match (index, self.pagination.as_ref()) {
                        (Some(index), Some(pagination)) => {
                            pagination.paragraph_pages.get(index).map(|paragraphs| {
                                let mut paragraphs = paragraphs.clone();
                                if screenplay {
                                    // The title page is not counted: p. 2 is p. 1.
                                    for page in &mut paragraphs {
                                        *page = page.saturating_sub(1).max(1);
                                    }
                                }
                                PageNumbers {
                                    paragraphs,
                                    total: if screenplay {
                                        pagination.total.saturating_sub(1).max(1)
                                    } else {
                                        pagination.total
                                    },
                                    stale: self.pagination_counting,
                                }
                            })
                        }
                        _ => None,
                    }
                };
                (
                    numbers,
                    project.book.show_page_markers && !audio_video,
                    self.focus_mode,
                )
            }
            None => (None, true, self.focus_mode),
        };
        self.editor.update(cx, |editor, cx| {
            editor.set_page_numbers(numbers, cx);
            editor.set_page_markers_visible(show_markers, cx);
            editor.set_page_margin_hidden(hidden, cx);
        });
    }

    /// Toggles page-start markers for this book and saves the choice in
    /// `book.toml`.
    pub(crate) fn toggle_page_markers(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.as_mut() else {
            return;
        };
        project.book.show_page_markers = !project.book.show_page_markers;
        let _ = project.save();
        self.view_menu = None;
        self.sync_page_margins(cx);
        cx.notify();
    }

    // --------------------------------------------------------------- saving

    pub(crate) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self.status = "Editing…".into();
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DELAY).await;
            let _ = this.update(cx, |app, cx| app.save_now(cx));
        }));
        cx.notify();
    }

    pub(crate) fn save_now(&mut self, cx: &mut Context<Self>) {
        self.save_task = None;
        let result = {
            let editor = self.editor.read(cx);
            match (self.project.as_mut(), self.current) {
                (Some(project), Some(id)) => Some(project.save_doc(id, editor.doc())),
                _ => None,
            }
        };
        if let Some(result) = result {
            let ok = result.is_ok();
            self.ai_today = self.project.as_ref().map(ai_requests_today).unwrap_or(0);
            self.status = match result {
                Ok(()) => "Saved".into(),
                Err(err) => format!("Couldn't save: {err}").into(),
            };
            if ok {
                self.record_today_words(cx);
            }
            cx.notify();
        }
        if self.route == Route::Cover {
            self.save_cover(cx);
        }
    }

    /// The book's current word count, including unsaved editor content.
    pub(crate) fn live_book_words(&self, cx: &gpui::App) -> u32 {
        let Some(project) = self.project.as_ref() else {
            return 0;
        };
        let node_words = self
            .current
            .and_then(|id| project.node(id))
            .map(|node| node.words)
            .unwrap_or(0);
        let chapter_words = self.editor.read(cx).word_count() as u32;
        project
            .total_words()
            .saturating_sub(node_words)
            .saturating_add(chapter_words)
    }

    fn record_today_words(&mut self, cx: &gpui::App) {
        if self.project.is_none() {
            return;
        }
        let total = self.live_book_words(cx);
        self.word_log
            .record(chrono::Local::now().date_naive(), total);
        if let Some(project) = self.project.as_ref() {
            let _ = self.word_log.save(project);
        }
    }

    pub(crate) fn open_progress(&mut self, cx: &mut Context<Self>) {
        self.record_today_words(cx);
        self.progress_open = true;
        cx.notify();
    }

    pub(crate) fn close_progress(&mut self, cx: &mut Context<Self>) {
        self.progress_open = false;
        cx.notify();
    }

    pub(crate) fn open_export_dialog(&mut self, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self.export_open = true;
        self.export_busy = false;
        self.export_note = None;
        // Keep the chosen format only if this book offers it.
        if let Some(project) = self.project.as_ref() {
            let offered = nugget_export::Format::for_template(&project.template.id);
            if !offered.contains(&self.export_format) {
                self.export_format = offered[0];
            }
        }
        cx.notify();
    }

    pub(crate) fn close_export_dialog(&mut self, cx: &mut Context<Self>) {
        self.export_open = false;
        cx.notify();
    }

    pub(crate) fn set_export_format(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.export_busy {
            return;
        }
        self.export_format = format;
        cx.notify();
    }

    pub(crate) fn set_tag_export(&mut self, mode: TagExportMode, cx: &mut Context<Self>) {
        if self.export_busy {
            return;
        }
        let Some(project) = self.project.as_mut() else {
            return;
        };
        if project.book.tag_export == mode {
            return;
        }
        project.book.tag_export = mode;
        let _ = project.save();
        cx.notify();
    }

    pub(crate) fn commit_go_to_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.go_to_page.is_none() {
            return;
        }
        self.go_to_page = None;
        let text = self.page_input.read(cx).text().to_string();
        if let Ok(page) = text.trim().parse::<usize>() {
            self.editor
                .update(cx, |editor, cx| editor.go_to_page(page, cx));
        }
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn close_go_to_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.go_to_page.take().is_some() {
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
        }
    }

    pub(crate) fn export_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_busy || self.project.is_none() {
            return;
        }
        self.save_now(cx);
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let path = project.root().to_path_buf();
        let format = self.export_format;
        if let Ok(snapshots) = Snapshots::for_project(project) {
            let _ = snapshots.take("Snapshot before export");
        }
        self.export_busy = true;
        self.export_note = Some(format!("Preparing {}…", format.label()).into());
        self.export_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let project = Project::open(&path).map_err(|err| err.to_string())?;
                    export_project(&project, &[format]).map_err(|err| err.to_string())
                })
                .await;
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    app.export_busy = false;
                    match result {
                        Ok(paths) => {
                            app.export_open = false;
                            let name = paths
                                .first()
                                .and_then(|path| path.file_name())
                                .map(|name| name.to_string_lossy().to_string())
                                .unwrap_or_else(|| {
                                    format!(
                                        "{}.{}",
                                        app.export_format.label(),
                                        app.export_format.extension()
                                    )
                                });
                            app.status = format!("Exported {name}").into();
                            app.export_note = None;
                            if let Some(path) = paths.first() {
                                cx.reveal_path(path);
                            }
                        }
                        Err(err) => {
                            app.export_note = Some(format!("Export failed: {err}").into());
                        }
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    /// Offer the shareable `.nugget` package from the export dialog.
    pub(crate) fn export_package_from_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export_open = false;
        self.export_nugget(&ExportAll, window, cx);
    }

    // ------------------------------------------------------------- actions

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
    }

    fn new_book(&mut self, _: &NewBook, _: &mut Window, cx: &mut Context<Self>) {
        self.route = Route::NewProject;
        self.notice = None;
        cx.notify();
    }

    fn open_project_action(
        &mut self,
        _: &OpenProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_project_dialog(window, cx);
    }

    pub(crate) fn new_section(
        &mut self,
        _: &NewSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.current else {
            return;
        };
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let (parent, index, kind) =
            locate(&project.book.nodes, current, None).unwrap_or((None, 0, NodeKind::Chapter));
        if kind == project.template.unit_kind() || Some(kind) == project.template.part_kind() {
            self.prompt_new_node(kind, parent, Some(index + 1), window, cx);
            return;
        }
        let title = format!("New {}", project.template.label_for(kind).to_lowercase());
        let result = self.project.as_mut().expect("project exists").add_node(
            parent,
            Some(index + 1),
            Node::new(kind, title),
        );
        match result {
            Ok(id) => self.open_node(id, window, cx),
            Err(err) => {
                self.status = format!("Couldn't add a section: {err}").into();
                cx.notify();
            }
        }
    }

    // ------------------------------------------------------- book structure

    /// Adds a new outer grouping node ("Part"/"Act"/"Section") to the book.
    pub(crate) fn add_part(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let Some(kind) = project.template.part_kind() else {
            return;
        };
        self.prompt_new_node(kind, None, Some(project.manuscript_end()), window, cx);
    }

    /// Adds a new content unit ("Chapter"/"Poem"). When `near` sits inside a
    /// part the unit is appended to that part; otherwise it goes at the top
    /// level, keeping a flat manuscript flat.
    pub(crate) fn add_chapter(
        &mut self,
        near: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let part_kind = project.template.part_kind();
        let end = project.manuscript_end();
        let parent = match near {
            Some(id) => top_ancestor(&project.book.nodes, id),
            None => project.book.nodes[..end].last(),
        }
        .filter(|node| Some(node.kind) == part_kind)
        .map(|node| node.id);
        self.prompt_new_node(
            project.template.unit_kind(),
            parent,
            parent.is_none().then_some(end),
            window,
            cx,
        );
    }

    /// Add beside a chapter, or use the normal placement rules for a container.
    pub(crate) fn add_chapter_after(
        &mut self,
        target: Ulid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project.as_ref() else {
            return;
        };
        if let Some((parent, index, kind)) = locate(&project.book.nodes, target, None)
            && kind == project.template.unit_kind()
        {
            self.prompt_new_node(kind, parent, Some(index + 1), window, cx);
        } else {
            self.add_chapter(Some(target), window, cx);
        }
    }

    fn prompt_new_node(
        &mut self,
        kind: NodeKind,
        parent: Option<Ulid>,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rename_target = None;
        self.new_node = Some(NewNode {
            kind,
            parent,
            index,
        });
        self.rename_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.focus_view(&self.rename_input, window);
        cx.notify();
    }

    pub(crate) fn create_node(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .rename_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        if title.is_empty() {
            return;
        }
        let (Some(pending), Some(project)) = (self.new_node.take(), self.project.as_mut()) else {
            return;
        };
        match project.add_node(
            pending.parent,
            pending.index,
            Node::new(pending.kind, title),
        ) {
            Ok(id) => self.open_node(id, window, cx),
            Err(err) => {
                self.status = format!(
                    "Couldn't add a {}: {err}",
                    project.template.label_for(pending.kind).to_lowercase()
                )
                .into();
                cx.notify();
            }
        }
    }

    pub(crate) fn begin_rename(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self
            .project
            .as_ref()
            .and_then(|project| project.node(id))
            .map(|node| node.title.clone())
        else {
            return;
        };
        self.rename_target = Some(id);
        self.rename_input
            .update(cx, |input, cx| input.set_value(title, window, cx));
        let handle = self.rename_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.rename_target.take() else {
            return;
        };
        let title = self
            .rename_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        if title.is_empty() {
            self.rename_target = Some(id);
            self.status = "A title is required.".into();
            cx.notify();
            return;
        }
        if let Some(project) = self.project.as_mut() {
            if let Some(node) = project.node_mut(id) {
                node.title = title;
            }
            let _ = project.save();
        }
        self.refresh_context();
        cx.notify();
    }

    pub(crate) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_target = None;
        cx.notify();
    }

    /// Opens the synopsis editor for a chapter, scene or poem.
    pub(crate) fn begin_synopsis(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = self.project.as_ref().and_then(|project| project.node(id)) else {
            return;
        };
        if !node.kind.has_synopsis() {
            return;
        }
        let current = node.synopsis.clone();
        self.synopsis_target = Some(id);
        self.synopsis_input
            .update(cx, |input, cx| input.set_value(current, window, cx));
        let handle = self.synopsis_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn commit_synopsis(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.synopsis_target.take() else {
            return;
        };
        let synopsis = self
            .synopsis_input
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string();
        if let Some(project) = self.project.as_mut() {
            if let Some(node) = project.node_mut(id) {
                node.synopsis = synopsis;
            }
            let _ = project.save();
        }
        self.refresh_context();
        cx.notify();
    }

    pub(crate) fn cancel_synopsis(&mut self, cx: &mut Context<Self>) {
        self.synopsis_target = None;
        cx.notify();
    }

    pub(crate) fn delete_node(&mut self, id: Ulid, cx: &mut Context<Self>) {
        let (result, next, current_valid) = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let result = project.remove_node(id);
            let next = first_text_node(project);
            let current_valid = self
                .current
                .map_or(true, |current| project.node(current).is_some());
            (result, next, current_valid)
        };
        self.delete_target = None;
        match result {
            Ok(_) => {
                if !current_valid {
                    match next {
                        Some(id) => self.load_node_doc(id, cx),
                        None => {
                            self.current = None;
                            self.loading_doc = true;
                            self.editor
                                .update(cx, |editor, cx| editor.set_doc(ChapterDoc::default(), cx));
                            self.loading_doc = false;
                        }
                    }
                }
                self.refresh_context();
                cx.notify();
            }
            Err(err) => {
                self.status = format!("Couldn't delete: {err}").into();
                cx.notify();
            }
        }
    }

    pub(crate) fn set_node_done(&mut self, id: Ulid, done: bool, cx: &mut Context<Self>) {
        let result = {
            let Some(project) = self.project.as_mut() else {
                return;
            };
            let Some(node) = project.node_mut(id) else {
                return;
            };
            node.status = if done { Status::Done } else { Status::Drafting };
            project.save()
        };
        self.status = match result {
            Ok(()) => {
                if done {
                    "Marked as done".into()
                } else {
                    "Marked as drafting".into()
                }
            }
            Err(err) => format!("Couldn't save: {err}").into(),
        };
        cx.notify();
    }

    // ---------------------------------------------------------------- notes

    /// Inserts workspace material at the range captured when the picker
    /// opened. Selected text is replaced, and the caret ends after the insert.
    fn insert_at_caret(
        &mut self,
        text: &str,
        link: Option<&str>,
        reference: Option<(ReferenceKind, Ulid)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            return;
        }
        let current = self.editor.read(cx).selected_range();
        let range = picker_insert_range(self.insert_picker.as_ref(), current);
        self.insert_picker = None;
        let reference = reference.map(|(kind, id)| (kind, id.to_string()));
        self.editor.update(cx, |editor, cx| {
            editor.insert_reference_at(
                range,
                text,
                link,
                reference.as_ref().map(|(kind, id)| (*kind, id.as_str())),
                window,
                cx,
            );
        });
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn insert_research(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((label, url)) = self
            .research
            .sources
            .iter()
            .find(|source| source.id == id)
            .map(|source| {
                let url = if !source.doi.is_empty() {
                    Some(format!("https://doi.org/{}", source.doi))
                } else if !source.url.is_empty() {
                    Some(source.url.clone())
                } else {
                    None
                };
                (source.short_label(), url)
            })
        else {
            return;
        };
        self.insert_at_caret(
            &label,
            url.as_deref(),
            Some((ReferenceKind::Cite, id)),
            window,
            cx,
        );
    }

    pub(crate) fn insert_idea(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self
            .ideas
            .ideas
            .iter()
            .find(|idea| idea.id == id)
            .map(|idea| idea.text.clone())
        else {
            return;
        };
        let plain = match convert::from_markdown(&text) {
            Ok(doc) => convert::to_plain_text(&doc),
            Err(_) => text,
        };
        let plain = plain.trim_end_matches('\n').trim().to_string();
        self.insert_at_caret(&plain, None, None, window, cx);
    }

    pub(crate) fn insert_codex(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .codex
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.name.clone())
        else {
            return;
        };
        self.insert_at_caret(&name, None, Some((ReferenceKind::Codex, id)), window, cx);
    }

    /// Chooses a picture for the codex entry being edited. The file is copied
    /// into the project's `figures/` folder so the entry survives moves of the
    /// original.
    pub(crate) fn pick_codex_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a picture (PNG or JPEG)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let Some(path) = picked else {
                return;
            };
            let source = path.to_string_lossy().to_string();
            let _ = cx.update(|_, cx| {
                let _ = this.update(cx, |app, cx| {
                    let stored = app.editor.read(cx).import_image(&source);
                    if let Some(stored) = stored {
                        app.note_image = Some(stored);
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn clear_codex_image(&mut self, cx: &mut Context<Self>) {
        self.note_image = None;
        cx.notify();
    }

    pub(crate) fn open_research_dialog(
        &mut self,
        id: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, author, url) = id
            .and_then(|id| self.research.sources.iter().find(|source| source.id == id))
            .map(|source| {
                (
                    source.title.clone(),
                    source
                        .authors
                        .first()
                        .map(|author| {
                            if author.given.is_empty() {
                                author.family.clone()
                            } else {
                                format!("{} {}", author.given, author.family)
                            }
                        })
                        .unwrap_or_default(),
                    source.url.clone(),
                )
            })
            .unwrap_or_default();
        self.note_title_input
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.note_author_input
            .update(cx, |input, cx| input.set_value(author, window, cx));
        self.note_url_input
            .update(cx, |input, cx| input.set_value(url, window, cx));
        self.note_dialog = Some(NoteDialog::Research { id });
        let handle = self.note_title_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn open_idea_dialog(
        &mut self,
        id: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = id
            .and_then(|id| self.ideas.ideas.iter().find(|idea| idea.id == id))
            .map(|idea| idea.text.clone())
            .unwrap_or_default();
        let doc = if text.trim().is_empty() {
            ChapterDoc::default()
        } else {
            convert::from_markdown(&text).unwrap_or_default()
        };
        let mut style = self.editor_style();
        // The idea editor sits in a roomier modal, so give the text a little
        // breathing room of its own.
        style.padding_x = 18.0;
        style.padding_y = 16.0;
        style.max_width = 660.0;
        let root = self
            .project
            .as_ref()
            .map(|project| project.root().to_path_buf());
        self.note_idea_editor.update(cx, move |editor, cx| {
            if let Some(root) = root {
                editor.set_project_root(root);
            }
            editor.set_style(style, cx);
            editor.set_doc(doc, cx);
        });
        self.note_dialog = Some(NoteDialog::Idea { id });
        self.note_idea_editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_codex_dialog(
        &mut self,
        id: Option<Ulid>,
        kind: CodexKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, aliases, description, image) = id
            .and_then(|id| self.codex.entries.iter().find(|entry| entry.id == id))
            .map(|entry| {
                (
                    entry.name.clone(),
                    entry.aliases.join(", "),
                    entry.description.clone(),
                    entry.image.clone(),
                )
            })
            .unwrap_or_default();
        self.note_name_input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.note_aliases_input
            .update(cx, |input, cx| input.set_value(aliases, window, cx));
        self.note_description_input
            .update(cx, |input, cx| input.set_value(description, window, cx));
        self.note_image = image;
        self.note_dialog = Some(NoteDialog::Codex { id, kind });
        let handle = self.note_name_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn close_note_dialog(&mut self, cx: &mut Context<Self>) {
        self.note_dialog = None;
        cx.notify();
    }

    pub(crate) fn save_note_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.note_dialog else {
            return;
        };
        match dialog {
            NoteDialog::Research { id } => {
                let title = self
                    .note_title_input
                    .read(cx)
                    .text()
                    .to_string()
                    .trim()
                    .to_string();
                if title.is_empty() {
                    self.status = "Give the source a title.".into();
                    cx.notify();
                    return;
                }
                let author = self
                    .note_author_input
                    .read(cx)
                    .text()
                    .to_string()
                    .trim()
                    .to_string();
                let url = self
                    .note_url_input
                    .read(cx)
                    .text()
                    .to_string()
                    .trim()
                    .to_string();
                let authors = if author.is_empty() {
                    Vec::new()
                } else {
                    vec![Author {
                        family: author,
                        given: String::new(),
                    }]
                };
                if let Some(id) = id {
                    if let Some(source) = self
                        .research
                        .sources
                        .iter_mut()
                        .find(|source| source.id == id)
                    {
                        source.title = title;
                        source.authors = authors;
                        source.url = url;
                    }
                } else {
                    let kind = if url.is_empty() { "book" } else { "web" };
                    self.research.sources.push(Source {
                        id: Ulid::generate(),
                        kind: kind.into(),
                        title,
                        authors,
                        year: None,
                        container: String::new(),
                        publisher: String::new(),
                        url,
                        doi: String::new(),
                        citation_key: String::new(),
                        linked_nodes: Vec::new(),
                        notes: String::new(),
                    });
                }
                let _ = self.research.save();
            }
            NoteDialog::Idea { id } => {
                let text = convert::to_markdown(self.note_idea_editor.read(cx).doc())
                    .trim()
                    .to_string();
                if text.is_empty() {
                    self.status = "Write the idea first.".into();
                    cx.notify();
                    return;
                }
                if let Some(id) = id {
                    if let Some(idea) = self.ideas.ideas.iter_mut().find(|idea| idea.id == id) {
                        idea.text = text;
                    }
                } else {
                    self.ideas.ideas.push(IdeaEntry {
                        id: Ulid::generate(),
                        text,
                    });
                }
                if let Some(project) = self.project.as_ref() {
                    let _ = self.ideas.save(project);
                }
            }
            NoteDialog::Codex { id, kind } => {
                let name = self
                    .note_name_input
                    .read(cx)
                    .text()
                    .to_string()
                    .trim()
                    .to_string();
                if name.is_empty() {
                    self.status =
                        format!("Give the {} a name.", kind.label().to_lowercase()).into();
                    cx.notify();
                    return;
                }
                let aliases = self
                    .note_aliases_input
                    .read(cx)
                    .text()
                    .to_string()
                    .split(',')
                    .map(str::trim)
                    .filter(|alias| !alias.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>();
                let description = self
                    .note_description_input
                    .read(cx)
                    .text()
                    .to_string()
                    .trim()
                    .to_string();
                if let Some(id) = id {
                    if let Some(entry) = self.codex.entries.iter_mut().find(|entry| entry.id == id)
                    {
                        entry.kind = kind;
                        entry.name = name;
                        entry.aliases = aliases;
                        entry.description = description;
                        entry.image = self.note_image.clone();
                    }
                } else {
                    self.codex.entries.push(CodexEntry {
                        id: Ulid::generate(),
                        kind,
                        name,
                        aliases,
                        description,
                        image: self.note_image.clone(),
                    });
                }
                if let Some(project) = self.project.as_ref() {
                    let _ = self.codex.save(project);
                }
            }
        }
        self.note_dialog = None;
        cx.notify();
    }

    pub(crate) fn request_note_delete(&mut self, target: NoteTarget, cx: &mut Context<Self>) {
        self.note_dialog = None;
        self.note_delete = Some(target);
        cx.notify();
    }

    pub(crate) fn cancel_note_delete(&mut self, cx: &mut Context<Self>) {
        self.note_delete = None;
        cx.notify();
    }

    pub(crate) fn confirm_note_delete(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.note_delete.take() else {
            return;
        };
        match target {
            NoteTarget::Research(id) => {
                self.research.sources.retain(|source| source.id != id);
                let _ = self.research.save();
            }
            NoteTarget::Idea(id) => {
                self.ideas.ideas.retain(|idea| idea.id != id);
                if let Some(project) = self.project.as_ref() {
                    let _ = self.ideas.save(project);
                }
            }
            NoteTarget::Codex(id) => {
                self.codex.entries.retain(|entry| entry.id != id);
                if let Some(project) = self.project.as_ref() {
                    let _ = self.codex.save(project);
                }
            }
        }
        cx.notify();
    }

    fn toggle_assistant(&mut self, _: &ToggleAssistant, _: &mut Window, cx: &mut Context<Self>) {
        if self.route == Route::Project {
            self.inspector_visible = !self.inspector_visible;
            cx.notify();
        }
    }

    fn new_conversation(
        &mut self,
        _: &NewConversation,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route != Route::Project {
            return;
        }
        self.assistant
            .update(cx, |assistant, cx| assistant.begin_new_conversation(cx));
        cx.notify();
    }

    /// Opens the same AI actions as the right-click menu at the selection.
    fn ai_actions(&mut self, _: &AiActions, _window: &mut Window, cx: &mut Context<Self>) {
        if self.route != Route::Project || self.center_tab != CenterTab::Write {
            return;
        }
        let (range, text, anchor) = {
            let editor = self.editor.read(cx);
            let mut range = editor.selected_range();
            if range.is_empty() {
                range = editor.doc().block_at(editor.cursor_offset()).range;
            }
            let text = editor.doc().slice(range.clone());
            let anchor = editor.selection_bounds(&range).map(|bounds| {
                point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.),
                )
            });
            (range, text, anchor)
        };
        self.selection_capture = Some(SelectionCapture { range, text });
        self.selection_menu = Some(anchor.unwrap_or_else(|| point(px(320.), px(240.))));
        self.insert_picker = None;
        self.context_menu = None;
        cx.notify();
    }

    fn handle_assistant_event(&mut self, event: AssistantEvent, cx: &mut Context<Self>) {
        match event {
            AssistantEvent::InlineStarted { range } => {
                self.inline_review = Some(InlineReview {
                    range,
                    original: String::new(),
                    replacement: String::new(),
                    reason: String::new(),
                    running: true,
                    error: None,
                    action: String::new(),
                    provider: String::new(),
                    model: String::new(),
                    chars_sent: 0,
                    chars_received: 0,
                });
            }
            AssistantEvent::InlineReady {
                range,
                original,
                replacement,
                reason,
                action,
                provider,
                model,
                chars_sent,
                chars_received,
            } => {
                self.inline_review = Some(InlineReview {
                    range,
                    original,
                    replacement,
                    reason,
                    running: false,
                    error: None,
                    action: action.id().to_string(),
                    provider,
                    model,
                    chars_sent,
                    chars_received,
                });
            }
            AssistantEvent::InlineFailed(message) => {
                if let Some(review) = self.inline_review.as_mut() {
                    review.running = false;
                    review.error = Some(message.into());
                    // Let an inline error clear itself after a few seconds.
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_secs(6)).await;
                        let _ = this.update(cx, |app, cx| {
                            if app
                                .inline_review
                                .as_ref()
                                .is_some_and(|review| review.error.is_some())
                            {
                                app.inline_review = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                } else {
                    let text: SharedString = message.into();
                    self.status = text.clone();
                    // Clear a transient status error after a few seconds.
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_secs(6)).await;
                        let _ = this.update(cx, |app, cx| {
                            if app.status == text {
                                app.status = "Ready".into();
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
            AssistantEvent::ProofreadProgress { done, total } => {
                if let Some(session) = self.proofread.as_mut() {
                    session.running = true;
                    session.done = done;
                    session.total = total;
                }
            }
            AssistantEvent::ProofreadReady {
                corrections,
                provider,
                model,
                chars_sent,
                chars_received,
            } => {
                let message = corrections
                    .is_empty()
                    .then(|| SharedString::from("No corrections needed"));
                let active = (!corrections.is_empty()).then_some(0);
                let done = self.proofread.as_ref().map(|s| s.done).unwrap_or(1);
                let total = self.proofread.as_ref().map(|s| s.total).unwrap_or(1).max(1);
                self.proofread = Some(ProofreadSession {
                    corrections,
                    active,
                    running: false,
                    done,
                    total,
                    error: None,
                    message,
                    provider,
                    model,
                    chars_sent,
                    chars_received,
                });
                self.log_proofread();
                self.relocate_proofread(cx);
                self.sync_proofread_highlights(cx);
                if let Some(session) = self.proofread.as_ref() {
                    if let Some(index) = session.active {
                        self.proofread_set_active(index, cx);
                    }
                }
            }
            AssistantEvent::ProofreadFailed(message) => {
                if let Some(session) = self.proofread.as_mut() {
                    session.running = false;
                    session.error = Some(message.into());
                } else {
                    self.status = message.into();
                }
            }
            AssistantEvent::OpenProviders => {
                self.route = Route::Settings;
                self.settings_section = SettingsSection::Providers;
            }
            AssistantEvent::ProviderChanged { id } => {
                self.settings.ai_text_provider = Some(id);
                self.settings.save();
            }
            AssistantEvent::Close => self.inspector_visible = false,
        }
        cx.notify();
    }

    pub(crate) fn accept_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.inline_review.clone() else {
            return;
        };
        if review.running {
            return;
        }
        let doc = self.editor.read(cx).doc().text();
        let original = review.original.clone();
        let range = if original.is_empty() {
            Some(review.range.clone())
        } else if doc.get(review.range.clone()) == Some(original.as_str()) {
            Some(review.range.clone())
        } else {
            let mut matches = doc.match_indices(&original);
            let first = matches
                .next()
                .map(|(start, _)| start..start + original.len());
            if matches.next().is_some() {
                None
            } else {
                first
            }
        };
        let Some(range) = range else {
            if let Some(review) = self.inline_review.as_mut() {
                review.running = false;
                review.error = Some("Out of date".into());
            }
            cx.notify();
            return;
        };
        let applied = self.editor.update(cx, |editor, cx| {
            editor.apply_suggestion(range, &review.replacement, window, cx)
        });
        if applied {
            self.log_inline(&review, true);
            self.inline_review = None;
        } else if let Some(review) = self.inline_review.as_mut() {
            review.error = Some("Couldn't apply this change.".into());
        }
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn reject_inline(&mut self, cx: &mut Context<Self>) {
        if let Some(review) = self.inline_review.take() {
            self.log_inline(&review, false);
        }
        cx.notify();
    }

    fn log_inline(&self, review: &InlineReview, applied: bool) {
        let ctx = self.context.borrow();
        if ctx.root.as_os_str().is_empty() {
            return;
        }
        let entry = AiLogEntry {
            at: chrono::Utc::now(),
            node: ctx.node,
            action: if review.action.is_empty() {
                "inline_edit".to_string()
            } else {
                review.action.clone()
            },
            provider: review.provider.clone(),
            model: review.model.clone(),
            chars_sent: review.chars_sent,
            chars_received: review.chars_received,
            applied,
        };
        if let Err(err) = AiLog::at(&ctx.root).append(&entry) {
            tracing::warn!("couldn't write the AI-use log: {err}");
        }
    }

    // ----------------------------------------------------------- proofreading

    /// Starts a proofreading run on the selection, or the whole chapter when
    /// nothing is selected.
    pub(crate) fn start_proofread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.route != Route::Project || self.center_tab != CenterTab::Write {
            return;
        }
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let poem = project.template.id == "poem"
            || self
                .current
                .and_then(|id| project.node(id))
                .is_some_and(|node| node.kind == NodeKind::Poem);
        let rules = ProofreadRules {
            spelling: project.book.spelling,
            keep_terms: self
                .codex
                .entries
                .iter()
                .flat_map(|entry| {
                    std::iter::once(entry.name.clone()).chain(entry.aliases.iter().cloned())
                })
                .filter(|name| !name.trim().is_empty())
                .collect(),
            poem,
        };
        let scope = {
            let editor = self.editor.read(cx);
            let range = editor.selected_range();
            (!range.is_empty()).then_some(range)
        };
        self.selection_menu = None;
        self.selection_capture = None;
        self.context_menu = None;
        self.inline_review = None;
        self.proofread = Some(ProofreadSession {
            corrections: Vec::new(),
            active: None,
            running: true,
            done: 0,
            total: 0,
            error: None,
            message: None,
            provider: String::new(),
            model: String::new(),
            chars_sent: 0,
            chars_received: 0,
        });
        self.sync_proofread_highlights(cx);
        self.assistant.update(cx, |assistant, cx| {
            assistant.run_proofread(scope, rules, cx)
        });
        self.status = "Proofreading…".into();
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn log_proofread(&self) {
        let ctx = self.context.borrow();
        if ctx.root.as_os_str().is_empty() {
            return;
        }
        let Some(session) = self.proofread.as_ref() else {
            return;
        };
        let entry = AiLogEntry {
            at: chrono::Utc::now(),
            node: ctx.node,
            action: "proofread".to_string(),
            provider: session.provider.clone(),
            model: session.model.clone(),
            chars_sent: session.chars_sent,
            chars_received: session.chars_received,
            applied: session
                .corrections
                .iter()
                .any(|c| c.status == CorrectionStatus::Applied),
        };
        if let Err(err) = AiLog::at(&ctx.root).append(&entry) {
            tracing::warn!("couldn't write the AI-use log: {err}");
        }
    }

    /// Re-finds each pending correction from its paragraph, so earlier edits
    /// don't leave the list pointing at the wrong words.
    fn relocate_proofread(&mut self, cx: &mut Context<Self>) {
        let blocks = self.editor.read(cx).doc().blocks();
        let Some(session) = self.proofread.as_mut() else {
            return;
        };
        for correction in &mut session.corrections {
            if correction.status.is_pending()
                && let Some(range) =
                    locate_proofread(&blocks, correction.paragraph, &correction.original)
            {
                correction.range = range;
            }
        }
    }

    fn sync_proofread_highlights(&mut self, cx: &mut Context<Self>) {
        let color = self.theme.accent_soft;
        let decorations = self
            .proofread
            .as_ref()
            .map(|session| {
                session
                    .corrections
                    .iter()
                    .filter(|correction| correction.status.is_pending())
                    .map(|correction| Decoration {
                        range: correction.range.clone(),
                        kind: DecorationKind::Highlight(color),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.editor
            .update(cx, |editor, cx| editor.set_corrections(decorations, cx));
    }

    /// Sets the correction the popover points at, without moving the caret.
    pub(crate) fn proofread_set_active(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(session) = self.proofread.as_mut() else {
            return;
        };
        if session
            .corrections
            .get(index)
            .is_some_and(|correction| correction.status.is_pending())
        {
            session.active = Some(index);
            cx.notify();
        }
    }

    fn proofread_goto(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(session) = self.proofread.as_mut() else {
            return;
        };
        let Some(correction) = session.corrections.get(index) else {
            return;
        };
        if !correction.status.is_pending() {
            return;
        }
        let range = correction.range.clone();
        session.active = Some(index);
        self.editor
            .update(cx, |editor, cx| editor.set_selection(range, cx));
        cx.notify();
    }

    fn proofread_after_change(&mut self, active_from: usize, cx: &mut Context<Self>) {
        if let Some(session) = self.proofread.as_mut() {
            session.active = next_pending(&session.corrections, active_from);
        }
        self.relocate_proofread(cx);
        self.sync_proofread_highlights(cx);
        cx.notify();
    }

    pub(crate) fn proofread_accept(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.proofread.as_ref() else {
            return;
        };
        let Some(correction) = session.corrections.get(index) else {
            return;
        };
        if !correction.status.is_pending() {
            return;
        }
        let paragraph = correction.paragraph;
        let original = correction.original.clone();
        let corrected = correction.corrected.clone();
        let blocks = self.editor.read(cx).doc().blocks();
        let applied = locate_proofread(&blocks, paragraph, &original).is_some_and(|range| {
            if self.editor.read(cx).doc().slice(range.clone()) != original {
                return false;
            }
            self.editor.update(cx, |editor, cx| {
                editor.apply_suggestion(range, &corrected, window, cx)
            })
        });
        if let Some(correction) = self
            .proofread
            .as_mut()
            .and_then(|session| session.corrections.get_mut(index))
        {
            correction.status = if applied {
                CorrectionStatus::Applied
            } else {
                CorrectionStatus::Stale
            };
        }
        self.proofread_after_change(index, cx);
    }

    pub(crate) fn proofread_reject(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(session) = self.proofread.as_mut() else {
            return;
        };
        if let Some(correction) = session.corrections.get_mut(index)
            && correction.status.is_pending()
        {
            correction.status = CorrectionStatus::Rejected;
        }
        self.proofread_after_change(index, cx);
    }

    pub(crate) fn proofread_accept_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let indices: Vec<usize> = self
            .proofread
            .as_ref()
            .map(|session| {
                session
                    .corrections
                    .iter()
                    .enumerate()
                    .filter(|(_, correction)| correction.status.is_pending())
                    .map(|(index, _)| index)
                    .collect()
            })
            .unwrap_or_default();
        for index in indices {
            self.proofread_accept(index, window, cx);
        }
    }

    pub(crate) fn proofread_reject_all(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.proofread.as_mut() {
            for correction in &mut session.corrections {
                if correction.status.is_pending() {
                    correction.status = CorrectionStatus::Rejected;
                }
            }
            session.active = None;
        }
        self.sync_proofread_highlights(cx);
        cx.notify();
    }

    /// Moves to the next or previous pending correction.
    pub(crate) fn proofread_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(session) = self.proofread.as_ref() else {
            return;
        };
        let pending: Vec<usize> = session
            .corrections
            .iter()
            .enumerate()
            .filter(|(_, correction)| correction.status.is_pending())
            .map(|(index, _)| index)
            .collect();
        if pending.is_empty() {
            if let Some(session) = self.proofread.as_mut() {
                session.active = None;
            }
            cx.notify();
            return;
        }
        let position = session
            .active
            .and_then(|active| pending.iter().position(|index| *index == active));
        let len = pending.len();
        let next = match (position, forward) {
            (Some(position), true) => pending[(position + 1) % len],
            (Some(position), false) => pending[(position + len - 1) % len],
            (None, true) => pending[0],
            (None, false) => pending[len - 1],
        };
        self.proofread_goto(next, cx);
    }

    pub(crate) fn dismiss_proofread(&mut self, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.cancel_proofread(cx));
        self.proofread = None;
        self.editor
            .update(cx, |editor, cx| editor.set_corrections(Vec::new(), cx));
        self.status = "Ready".into();
        cx.notify();
    }

    pub(crate) fn open_settings(
        &mut self,
        _: &OpenKeys,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route == Route::Cover {
            self.save_cover(cx);
        }
        self.refresh_preference_selects(window, cx);
        self.route = Route::Settings;
        cx.notify();
    }

    pub(crate) fn set_settings_section(
        &mut self,
        section: SettingsSection,
        cx: &mut Context<Self>,
    ) {
        self.settings_section = section;
        cx.notify();
    }

    /// Applies a choice from one of the preferred-model dropdowns: the
    /// provider becomes the preferred one for `role`, and its configured
    /// model is the chosen model.
    pub(crate) fn apply_preferred_model(
        &mut self,
        role: ModelRole,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let Some((provider_id, model)) = PreferredModel::decode(&value) else {
            return;
        };
        let provider_id = provider_id.to_string();
        let Some(provider) = self.ai_config.providers.get_mut(&provider_id) else {
            return;
        };
        provider.model = model.to_string();
        crate::paths::save_ai_config(&self.ai_config);

        match role {
            ModelRole::Text => self.settings.ai_text_provider = Some(provider_id.clone()),
            ModelRole::Image => self.settings.ai_image_provider = Some(provider_id.clone()),
            ModelRole::Voice => self.settings.ai_voice_provider = Some(provider_id.clone()),
        }
        self.settings.save();
        if role == ModelRole::Voice {
            // Voices differ per provider; the book keeps its gender and the new
            // provider's own pick (or default) is used.
            self.load_voices(true, cx);
        }

        let config = self.ai_config.clone();
        self.assistant.update(cx, |assistant, cx| {
            assistant.set_config(config, cx);
            if role == ModelRole::Text {
                assistant.set_provider_override(Some(provider_id), cx);
            }
        });
        cx.notify();
    }

    /// Rebuilds the preferred-model selects from the current config and saved
    /// preferences (the assistant header can change the text choice too).
    fn refresh_preference_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.ai_config.clone();
        let text = self.settings.ai_text_provider.clone();
        let image = self.settings.ai_image_provider.clone();
        let voice = self.settings.ai_voice_provider.clone();
        self.text_model_select.update(cx, |state, cx| {
            let (items, index) = preferred_model_groups(&config, ModelRole::Text, text.as_deref());
            state.set_items(items, window, cx);
            state.set_selected_index(index, window, cx);
        });
        self.image_model_select.update(cx, |state, cx| {
            let (items, index) =
                preferred_model_groups(&config, ModelRole::Image, image.as_deref());
            state.set_items(items, window, cx);
            state.set_selected_index(index, window, cx);
        });
        self.voice_model_select.update(cx, |state, cx| {
            let (items, index) =
                preferred_model_groups(&config, ModelRole::Voice, voice.as_deref());
            state.set_items(items, window, cx);
            state.set_selected_index(index, window, cx);
        });
    }

    pub(crate) fn set_sync(&mut self, sync: SyncTarget, cx: &mut Context<Self>) {
        self.settings.sync = sync;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: AppearanceMode, cx: &mut Context<Self>) {
        if self.settings.appearance == appearance {
            return;
        }
        self.settings.appearance = appearance;
        self.settings.save();
        self.apply_appearance(cx);
    }

    pub(crate) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        if self.settings.language == language {
            return;
        }
        self.settings.language = language;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_font(&mut self, kind: FontKind, font: &str, cx: &mut Context<Self>) {
        kind.set(&mut self.settings.typography, font);
        self.settings.save();
        let typography = self.settings.typography.clone();
        if let Some(project) = self.project.as_mut()
            && !project.template.is_script()
            && let Err(err) = crate::font_library::sync_project_fonts(project, &typography)
        {
            tracing::error!("couldn't copy fonts into the book: {err}");
        }
        self.apply_editor_style(cx);
        cx.notify();
    }

    pub(crate) fn open_font_menu(
        &mut self,
        kind: FontKind,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.font_menu = Some(FontMenu { kind, anchor });
        self.font_search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.font_search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn open_fonts_modal(
        &mut self,
        kind: FontKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.font_menu = None;
        self.fonts_modal_token = self.fonts_modal_token.wrapping_add(1);
        self.font_download_task = None;
        self.fonts_modal = Some(FontsModal {
            kind,
            downloading: None,
            errors: std::collections::BTreeMap::new(),
        });
        self.fonts_modal_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.fonts_modal_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.ensure_fonts_catalogue(cx);
        cx.notify();
    }

    pub(crate) fn close_fonts_modal(&mut self, cx: &mut Context<Self>) {
        if self.fonts_modal.take().is_some() {
            self.fonts_modal_token = self.fonts_modal_token.wrapping_add(1);
            self.font_download_task = None;
        }
        cx.notify();
    }

    fn ensure_fonts_catalogue(&mut self, cx: &mut Context<Self>) {
        if self.fonts_catalogue.is_some() || self.fonts_catalogue_loading {
            return;
        }
        self.fonts_catalogue_loading = true;
        self.fonts_catalogue_unavailable = false;
        self.fonts_catalogue_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::font_library::load_catalogue() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.fonts_catalogue_loading = false;
                match result {
                    Some(catalogue) => {
                        app.fonts_catalogue = Some(catalogue.fonts);
                        app.fonts_catalogue_unavailable = false;
                    }
                    None => {
                        app.fonts_catalogue_unavailable = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn use_downloaded_font(
        &mut self,
        kind: FontKind,
        family: &str,
        cx: &mut Context<Self>,
    ) {
        let label = kind.downloaded_label(family);
        self.font_menu = None;
        self.close_fonts_modal(cx);
        self.set_font(kind, &label, cx);
    }

    pub(crate) fn download_font(&mut self, family: &str, kind: FontKind, cx: &mut Context<Self>) {
        let Some(entry) = self
            .fonts_catalogue
            .as_ref()
            .and_then(|fonts| {
                fonts
                    .iter()
                    .find(|font| font.family.eq_ignore_ascii_case(family))
            })
            .cloned()
        else {
            return;
        };
        let Some(modal) = self.fonts_modal.as_mut() else {
            return;
        };
        if modal.downloading.is_some() {
            return;
        }
        modal.errors.remove(&entry.family);
        modal.downloading = Some(entry.family.clone());
        let token = self.fonts_modal_token;
        let family_key = entry.family.clone();
        let entry_ui = entry.clone();
        self.font_download_task = Some(cx.spawn(async move |this, cx| {
            let entry_task = entry.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let files = crate::font_library::download_family(&entry_task)?;
                    Ok::<_, String>(files)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.fonts_modal_token != token {
                    return;
                }
                let installed = match result {
                    Ok(files) => crate::font_library::install_library_font(&entry_ui, files),
                    Err(err) => Err(err),
                };
                match installed {
                    Ok((library_font, bytes)) => {
                        let batch: Vec<std::borrow::Cow<'static, [u8]>> =
                            bytes.into_iter().map(std::borrow::Cow::Owned).collect();
                        if !batch.is_empty()
                            && let Err(err) = cx.text_system().add_fonts(batch)
                        {
                            tracing::error!("couldn't load downloaded font: {err}");
                        }
                        crate::font_library::mark_family_loaded(&library_font.meta.family);
                        app.fonts_modal = None;
                        app.fonts_modal_token = app.fonts_modal_token.wrapping_add(1);
                        let label = kind.downloaded_label(&library_font.meta.family);
                        app.set_font(kind, &label, cx);
                    }
                    Err(_) => {
                        if let Some(modal) = app.fonts_modal.as_mut() {
                            modal.downloading = None;
                            modal
                                .errors
                                .insert(family_key, "Couldn't download, try again".into());
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn editor_style(&self) -> EditorStyle {
        self.theme.editor_style_with(
            font_family(&self.settings.typography.body),
            self.theme.mono_font(),
        )
    }

    fn apply_editor_style(&mut self, cx: &mut Context<Self>) {
        let style = self.editor_style();
        self.editor
            .update(cx, move |editor, cx| editor.set_style(style, cx));
    }

    fn take_snapshot(&mut self, _: &TakeSnapshot, _: &mut Window, cx: &mut Context<Self>) {
        self.save_now(cx);
        let result = {
            let Some(project) = self.project.as_ref() else {
                return;
            };
            let message = format!("Snapshot {}", chrono::Local::now().format("%Y-%m-%d %H:%M"));
            Snapshots::for_project(project).and_then(|snapshots| snapshots.take(&message))
        };
        match result {
            Ok(Some(info)) => {
                self.snapshot_label = util::clock_time(info.time);
                self.snapshot_count += 1;
                self.status = "Snapshot saved".into();
            }
            Ok(None) => self.status = "No changes since the last snapshot".into(),
            Err(err) => self.status = format!("Snapshot failed: {err}").into(),
        }
        cx.notify();
    }

    fn open_export_action(&mut self, _: &ExportAll, _: &mut Window, cx: &mut Context<Self>) {
        self.open_export_dialog(cx);
    }

    /// Export the project as a shareable `.nugget` package. Manuscript formats
    /// (PDF, EPUB, DOCX, Markdown) are offered by the export dialog.
    pub(crate) fn export_nugget(
        &mut self,
        _: &ExportAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for the .nugget export".into()),
        });
        self.status = "Choose a folder…".into();
        self.export_task = Some(cx.spawn_in(window, async move |this, cx| {
            let folder = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|_window, cx| {
                let _ = this.update(cx, |app, cx| {
                    let Some(folder) = folder else {
                        app.status = "Export cancelled".into();
                        cx.notify();
                        return;
                    };
                    let Some(project) = app.project.as_ref() else {
                        return;
                    };
                    let name = format!("{}.nugget", util::sanitize_filename(&project.book.title));
                    let destination = folder.join(name);
                    match project.export_package(&destination) {
                        Ok(()) => {
                            app.status = format!(
                                "Exported {}",
                                destination
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                            )
                            .into();
                            cx.reveal_path(&destination);
                        }
                        Err(err) => app.status = format!("Export failed: {err}").into(),
                    }
                    cx.notify();
                });
            });
        }));
        cx.notify();
    }

    /// Closes the insert picker and returns focus to the editor.
    pub(crate) fn close_insert_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.insert_picker.is_none() {
            return;
        }
        self.insert_picker = None;
        self.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_node.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }
        if self.fonts_modal.is_some() {
            self.close_fonts_modal(cx);
            return;
        }
        if self.font_menu.is_some() {
            self.font_menu = None;
            cx.notify();
            return;
        }
        if self.matter_picker_open {
            self.matter_picker_open = false;
            cx.notify();
            return;
        }
        if self.voice_confirm.is_some() {
            self.cancel_voice(cx);
            return;
        }
        if self.narration_panel.is_some() {
            self.close_narration_panel(cx);
            return;
        }
        if self.synopsis_target.is_some() {
            self.cancel_synopsis(cx);
            return;
        }
        if self.go_to_page.is_some() {
            self.close_go_to_page(window, cx);
            return;
        }
        if self.selection_menu.is_some() {
            self.selection_menu = None;
            self.selection_capture = None;
            cx.notify();
            return;
        }
        if self.inline_review.is_some() {
            self.inline_review = None;
            cx.notify();
            return;
        }
        if self.proofread.is_some() {
            self.dismiss_proofread(cx);
            return;
        }
        if self.insert_picker.is_some() {
            self.close_insert_picker(window, cx);
            return;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            cx.notify();
            return;
        }
        if self.view_menu.is_some() {
            self.view_menu = None;
            cx.notify();
            return;
        }
        if self.format_menu.is_some() {
            self.format_menu = None;
            cx.notify();
            return;
        }
        if self.book_details_open {
            self.book_details_open = false;
            cx.notify();
            return;
        }
        if self.book_menu_open {
            self.book_menu_open = false;
            cx.notify();
            return;
        }
        if self.reading.is_some() {
            self.stop_reading(cx);
            return;
        }
        if self.editor_toolbar.read(cx).search_is_open() {
            self.editor_toolbar
                .update(cx, |toolbar, cx| toolbar.close_search(window, cx));
            return;
        }
        if self.note_idea_toolbar.read(cx).search_is_open() {
            self.note_idea_toolbar
                .update(cx, |toolbar, cx| toolbar.close_search(window, cx));
            return;
        }
        if self
            .assistant
            .update(cx, |assistant, cx| assistant.dismiss_overlays(cx))
        {
            cx.notify();
        }
    }

    pub(crate) fn toggle_dark(
        &mut self,
        _: &ToggleDark,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.appearance = if self.dark {
            AppearanceMode::Light
        } else {
            AppearanceMode::Dark
        };
        self.settings.save();
        self.apply_appearance(cx);
    }

    /// Resolve the selected appearance against the system and apply it.
    fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        let dark = self
            .settings
            .appearance
            .is_dark(is_dark(cx.window_appearance()));
        self.dark = dark;
        let theme = AppTheme::resolve(self.settings.theme, dark);
        self.theme = theme;
        cx.set_global(theme);
        ComponentTheme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
        self.apply_editor_style(cx);
        cx.notify();
    }

    // ---------------------------------------------------------------- render
}

impl Render for NuggetApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.route != Route::Welcome {
            // Leaving Welcome ends the one-shot mark; returning shows it still.
            self.welcome_mark_start = None;
        }
        let context = match self.route {
            Route::Welcome => "Welcome",
            Route::NewProject => "NewProject",
            Route::Project => "ProjectView",
            Route::Cover => "CoverStudio",
            Route::Settings => "Settings",
        };
        let content: AnyElement = match self.route {
            Route::Welcome => views::welcome::render(self, cx),
            Route::NewProject => views::new_project::render(self, window, cx),
            Route::Project => views::project::render(self, cx),
            Route::Cover => views::cover::render(self, window, cx),
            Route::Settings => views::settings::render(self, window, cx),
        };

        let root = div()
            .key_context(context)
            .track_focus(&self.focus_handle)
            .size_full()
            .font_family(self.theme.ui_font())
            .text_color(self.theme.text)
            .bg(self.theme.page_bg)
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::new_book))
            .on_action(cx.listener(Self::open_project_action))
            .on_action(cx.listener(Self::new_section))
            .on_action(cx.listener(Self::toggle_assistant))
            .on_action(cx.listener(Self::new_conversation))
            .on_action(cx.listener(Self::ai_actions))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::take_snapshot))
            .on_action(cx.listener(Self::open_export_action))
            .on_action(cx.listener(Self::toggle_dark))
            .on_action(cx.listener(Self::dismiss));
        let mut root = crate::menus::listeners(root, cx)
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                // Space drives the player and tap-sync only when no text field
                // has focus (the app itself is focused).
                if event.keystroke.key == "space"
                    && app.focus_handle.is_focused(window)
                    && app.narration_space(cx)
                {
                    cx.stop_propagation();
                }
            }))
            .child(content);

        if let Some(overlay) = views::overlays::render(self, window, cx) {
            root = root.child(overlay);
        }
        root
    }
}

/// Splits a drafting reply into a headline and a blurb.
fn parse_draft(text: &str) -> (String, String) {
    let (mut headline, blurb) =
        if let Some(rest) = text.split_once("HEADLINE:").map(|(_, rest)| rest) {
            if let Some((head, body)) = rest.split_once("BLURB:") {
                (head.trim().to_string(), body.trim().to_string())
            } else {
                let mut lines = rest.lines();
                (
                    lines.next().unwrap_or("").trim().to_string(),
                    lines.collect::<Vec<_>>().join(" ").trim().to_string(),
                )
            }
        } else {
            let mut lines = text.lines().filter(|line| !line.trim().is_empty());
            (
                lines.next().unwrap_or("").trim().to_string(),
                lines.collect::<Vec<_>>().join(" ").trim().to_string(),
            )
        };
    // Keep the headline to one short line.
    headline = headline
        .split_whitespace()
        .take(15)
        .collect::<Vec<_>>()
        .join(" ");
    (headline, blurb)
}

fn first_text_node(project: &Project) -> Option<Ulid> {
    project
        .outline()
        .into_iter()
        .find(|(_, node)| !node.kind.is_container() && node.children.is_empty())
        .map(|(_, node)| node.id)
}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

fn locate(
    nodes: &[Node],
    id: Ulid,
    parent: Option<Ulid>,
) -> Option<(Option<Ulid>, usize, NodeKind)> {
    for (index, node) in nodes.iter().enumerate() {
        if node.id == id {
            return Some((parent, index, node.kind));
        }
        if let Some(found) = locate(&node.children, id, Some(node.id)) {
            return Some(found);
        }
    }
    None
}

/// The top-level node whose subtree contains `id`.
fn top_ancestor(nodes: &[Node], id: Ulid) -> Option<&Node> {
    nodes
        .iter()
        .find(|node| node.id == id || subtree_contains(node, id))
}

fn subtree_contains(node: &Node, id: Ulid) -> bool {
    node.id == id
        || node
            .children
            .iter()
            .any(|child| subtree_contains(child, id))
}

/// One preferred-model dropdown: a group per configured provider, with that
/// provider's models underneath. Falls back to the first model when the saved
/// preference is missing or no longer configured.
fn preferred_model_groups(
    config: &AiConfig,
    role: ModelRole,
    current: Option<&str>,
) -> (PreferredList, Option<IndexPath>) {
    let mut groups = Vec::new();
    let mut selected = None;
    let mut fallback = None;
    for (section, (provider_id, provider)) in config.providers_for(role).enumerate() {
        let mut models: Vec<&str> = provider_models(provider_id).to_vec();
        if !models.contains(&provider.model.as_str()) {
            models.insert(0, provider.model.as_str());
        }
        let configured_row = models
            .iter()
            .position(|model| *model == provider.model.as_str());
        let mut group = SelectGroup::new(provider.name.clone());
        for (row, model) in models.iter().enumerate() {
            group = group.item(PreferredModel::new(provider_id, &provider.name, model));
            if current == Some(provider_id) && *model == provider.model.as_str() {
                selected = Some(IndexPath::default().section(section).row(row));
            }
        }
        if section == 0 {
            fallback = configured_row.map(|row| IndexPath::default().section(0).row(row));
        }
        groups.push(group);
    }
    (SearchableVec::new(groups), selected.or(fallback))
}

/// A hash of everything that changes the printed pagination: the typeset
/// source and its layout options.
fn pagination_key(
    manuscript: &nugget_export::Manuscript,
    options: &nugget_export::PdfOptions,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let source = nugget_export::to_typst_source(manuscript, options);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

fn page_label(pages: u32, estimated: bool) -> String {
    let prefix = if estimated { "~" } else { "" };
    if pages == 1 {
        format!("{prefix}1 page")
    } else {
        format!("{prefix}{pages} pages")
    }
}

fn format_trim(width: f32, height: f32) -> String {
    let number = |value: f32| {
        let mut text = format!("{value:.2}");
        while text.contains('.') && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    };
    format!("{} × {} in", number(width), number(height))
}

/// "Draft.fdx" for messages.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn unique_project_path(dir: &Path, title: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dir);
    let base = util::sanitize_filename(title);
    let mut path = dir.join(format!("{base}.nugget"));
    let mut suffix = 2;
    while path.exists() {
        path = dir.join(format!("{base} {suffix}.nugget"));
        suffix += 1;
    }
    path
}

fn snapshot_info(project: &Project) -> (String, usize) {
    if !project.root().join(".git").exists() {
        return ("—".into(), 0);
    }
    match Snapshots::for_project(project).and_then(|snapshots| snapshots.list(50)) {
        Ok(list) => (
            list.first()
                .map(|info| util::clock_time(info.time))
                .unwrap_or_else(|| "—".into()),
            list.len(),
        ),
        Err(_) => ("—".into(), 0),
    }
}

fn ai_requests_today(project: &Project) -> usize {
    let today = chrono::Local::now().date_naive();
    AiLog::for_project(project)
        .entries()
        .map(|entries| {
            entries
                .iter()
                .filter(|entry| entry.at.with_timezone(&chrono::Local).date_naive() == today)
                .count()
        })
        .unwrap_or(0)
}

/// Portrait sizes commonly accepted by the image endpoints Nugget supports.
/// Add a model family here if its provider publishes a different set.
fn portrait_image_sizes(model: &str) -> &'static [&'static str] {
    let model = model.to_ascii_lowercase();
    if model.contains("dall-e-3") {
        &["1024x1792"]
    } else if model.contains("gpt-image") {
        &["1024x1536"]
    } else if model.contains("flux") {
        &["1024x1536", "1024x1792"]
    } else {
        &["1024x1536", "1024x1792"]
    }
}

fn parse_pixel_size(size: &str) -> Option<(f32, f32)> {
    let (width, height) = size.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// The portrait size whose proportions are closest to `target_ratio`.
fn closest_portrait_size(model: &str, target_ratio: f32) -> &'static str {
    portrait_image_sizes(model)
        .iter()
        .filter_map(|size| {
            let (width, height) = parse_pixel_size(size)?;
            Some((*size, (width / height - target_ratio).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(size, _)| size)
        .unwrap_or("1024x1536")
}

const AUTO_LIGHT_TEXT: u32 = 0xF7F2E7;
const AUTO_DARK_TEXT: u32 = 0x2A2A2A;

fn contrast_text(luma: f32) -> u32 {
    if luma < 0.5 {
        AUTO_LIGHT_TEXT
    } else {
        AUTO_DARK_TEXT
    }
}

fn color_luma(color: u32) -> f32 {
    let r = ((color >> 16) & 0xFF) as f32;
    let g = ((color >> 8) & 0xFF) as f32;
    let b = (color & 0xFF) as f32;
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

fn relative_luminance_u32(color: u32) -> f32 {
    relative_luminance_rgb([
        ((color >> 16) & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        (color & 0xFF) as u8,
    ])
}

fn relative_luminance_rgb(rgb: [u8; 3]) -> f32 {
    let channel = |value: u8| {
        let value = value as f32 / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])
}

fn contrast_ratio(a: f32, b: f32) -> f32 {
    let bright = a.max(b);
    let dark = a.min(b);
    (bright + 0.05) / (dark + 0.05)
}

/// Nudge the sampled edge colour toward the middle so the spine stays calm.
fn calm_color(rgb: [u8; 3], luma: f32) -> u32 {
    let factor = if luma > 0.6 {
        0.9
    } else if luma < 0.4 {
        1.1
    } else {
        1.0
    };
    let channel = |value: u8| ((value as f32 * factor).clamp(0.0, 255.0)) as u32;
    (channel(rgb[0]) << 16) | (channel(rgb[1]) << 8) | channel(rgb[2])
}

#[cfg(test)]
mod image_size_tests {
    use super::closest_portrait_size;

    #[test]
    fn picks_the_portrait_size_closest_to_the_front_artwork() {
        // 6 x 9 KDP with bleed: 6.125 / 9.25.
        assert_eq!(
            closest_portrait_size("gpt-image-1", 6.125 / 9.25),
            "1024x1536"
        );
        // 5 x 8 KDP with bleed: 5.125 / 8.25.
        assert_eq!(closest_portrait_size("flux-1.1", 5.125 / 8.25), "1024x1536");
        // DALL-E 3 only offers one portrait size.
        assert_eq!(closest_portrait_size("dall-e-3", 6.125 / 9.25), "1024x1792");
    }

    #[test]
    fn auto_colours_contrast_and_stay_calm() {
        assert_eq!(super::contrast_text(0.1), 0xF7F2E7);
        assert_eq!(super::contrast_text(0.9), 0x2A2A2A);
        let light = super::calm_color([240, 240, 240], 0.94);
        assert!(super::color_luma(light) < 0.94);
        let dark = super::calm_color([20, 20, 20], 0.08);
        assert!(super::color_luma(dark) > 0.08);
    }
}

#[cfg(test)]
mod pagination_tests {
    use super::*;

    #[test]
    fn page_labels_pluralise_and_mark_estimates() {
        assert_eq!(page_label(1, false), "1 page");
        assert_eq!(page_label(24, false), "24 pages");
        assert_eq!(page_label(1, true), "~1 page");
        assert_eq!(page_label(24, true), "~24 pages");
    }

    #[test]
    fn trim_labels_drop_trailing_zeros() {
        assert_eq!(format_trim(6.0, 9.0), "6 × 9 in");
        assert_eq!(format_trim(5.5, 8.5), "5.5 × 8.5 in");
        assert_eq!(format_trim(6.125, 9.25), "6.12 × 9.25 in");
    }
}

#[cfg(test)]
mod preferred_model_tests {
    use super::*;

    #[test]
    fn groups_select_the_providers_configured_model() {
        let mut config = AiConfig::example();
        config.providers.get_mut("deepseek").unwrap().model = "deepseek-flash".into();
        let (_groups, index) = preferred_model_groups(&config, ModelRole::Text, Some("deepseek"));
        // Text providers in id order: claude, deepseek, gemini, mistral, openai.
        assert_eq!(index, Some(IndexPath::default().section(1).row(1)));
    }

    #[test]
    fn missing_preference_falls_back_to_the_first_provider_model() {
        let config = AiConfig::example();
        let (_groups, index) = preferred_model_groups(&config, ModelRole::Text, None);
        assert_eq!(index, Some(IndexPath::default().section(0).row(0)));
    }

    #[test]
    fn a_custom_model_is_kept_in_its_provider_group() {
        let mut config = AiConfig::example();
        config.providers.get_mut("elevenlabs").unwrap().model = "my_voice".into();
        let (_groups, index) =
            preferred_model_groups(&config, ModelRole::Voice, Some("elevenlabs"));
        assert_eq!(index, Some(IndexPath::default().section(0).row(0)));
    }
}

#[cfg(test)]
mod insert_picker_tests {
    use super::{InsertKind, InsertPicker, picker_insert_range, point, px};

    #[test]
    fn picker_insert_uses_the_range_captured_when_it_opened() {
        let picker = InsertPicker {
            kind: InsertKind::Codex,
            at: point(px(10.), px(20.)),
            range: 3..7,
        };
        // The editor selection may have moved while the picker was open.
        assert_eq!(picker_insert_range(Some(&picker), 20..24), 3..7);
        // Without a picker, the caller falls back to the current selection.
        assert_eq!(picker_insert_range(None, 20..24), 20..24);
    }
}
