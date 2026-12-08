# Nugget workspace views

This describes the view switcher in the book workspace header and the
assistant panel. Each view shows the **same book** in a different way.
Switching views never changes the content, only how it is presented and edited.

The template (`templates/*.toml`) decides which views a project gets.

| Template | Views in the switcher |
| --- | --- |
| Non-fiction | Write · Corkboard · Outline · Research · Ideas |
| Fiction | Write · Corkboard · Timeline · Codex |
| Poem | Write · Sequence · Read aloud |

The active view is remembered per project. Write is always first and is the default.

---

## Non-fiction

### Write
The main view, where authors spend most of their time.

- **Left:** the binder (parts → chapters → sections) with status markers and word counts.
- **Centre:** the `ChapterEditor` showing the selected node.
- **Right:** the assistant panel (see "Assistant panel" below).
- Clicking a node in the binder opens it here.

### Corkboard
Every chapter as an index card, grouped by part.

- **Card contents:** chapter number, title, synopsis, status (Idea / Drafting / Revising / Done) and word count.
- **Purpose:** see the shape of the whole book at once.
- **Editing:**
  - Dragging a card reorders the book structure (`Project::move_node`).
  - Clicking a card opens that chapter in Write.
- **Toolbar:** status filter chips (All / Done / Drafting / Idea) and a "New card" button that adds a node.

### Outline
The same structure as a table.

- **Columns:** title, synopsis, status, word count and target per chapter.
- **Purpose:** scanning, editing synopses and statuses in bulk, and spotting thin or unfinished chapters.
- **Editing:** cells are editable in place and write back to `book.toml`.
- Corkboard is for rearranging; Outline is for reviewing.

### Research
The research library.

- **Contents:** PDFs, web clippings, notes and Zotero (CSL-JSON) sources.
- **Linking:** each source can be linked to one or more chapters (`nugget-research::Library`, `Source::linked_nodes`).
- **In Write:** opening a chapter shows its linked sources alongside the editor.
- **Citations:** sources are where they come from, and the bibliography is built from them.

### Ideas
A free-form board for material that has no place in the book yet.

- **Contents:** loose thoughts, examples, quotes, open questions.
- **Layout:** cards can be grouped freely.
- **Promotion:** any card can become a new section ("Make section"), which creates a node and moves the card's text into its document.

---

## Fiction

### Write
Same as non-fiction, with these differences:

- **Binder:** acts → chapters → scenes, with a POV tag on each scene.
- **Scene header:** above the editor, chips for POV, place, time and goal. They are stored in the node's `fields`, as defined by `scene_fields` in the template.
- **Names:** character names have a dotted underline linking to their codex entry.
- **Right panel:** the assistant, with one conversation for the scene (see "Assistant panel" below).

### Corkboard
Same as non-fiction, but cards are **scenes**. Each card shows its POV and status.

### Timeline
Scenes laid out by **story time** (e.g. "Day 1", "Day 3, dusk") instead of chapter order.

- **What it reveals:** flashbacks, overlapping scenes and gaps in time.
- **Editing:** dragging a scene on the timeline changes its time field, not its chapter order.

### Codex
Reference entries for characters, places and objects.

- **Entries:** details such as eyes, age, where they first appear, and what they want.
- **Continuity checks:** the checks compare scenes against the codex. For example, "Mira's eyes are brown in the codex but grey in this scene", with Fix text / Update codex / Ignore.
- **Assistant context:** codex entries relevant to a passage are included as the `notes` field of `PromptContext`.

---

## Poem

### Write
One poem at a time.

- **Gutter:** line numbers, syllable count per line, and rhyme letters.
- **Whitespace:** kept exactly as typed (poem blocks).
- **Form chips:** above the poem (e.g. "Quatrains · ABAB", "8 syllables per line"). Lines that break the guide are highlighted.
- **Right panel:** gentle "reading notes" on meter, sound, a question for the author, and sequencing.
- **Rewrites:** line rewrites are off by default (`rewrites_enabled = false`).

### Sequence
The order of poems within each section. In a collection, order is part of the meaning.

- **Editing:** drag to reorder.
- **Echoes:** reading notes can point out which poems echo each other ("'Small Hours' picks up its last image of sleep").

### Read aloud
Plays the poem back so the author can hear its rhythm. Later this connects to AI narration.

---

## Assistant panel (right side of Write)

One conversation per chapter, toggled with the ✦ button or ⌘L. Questions, chat,
checks and short-form all go into the same thread. Earlier threads are kept in a
per-chapter history.

- **Header:** the provider dropdown, a *New conversation* button (⌘⇧L) and a
  *History* button. The overflow menu also offers *New conversation*.
- **History:** lists earlier conversations newest first (for example
  “6 Dec · Tighten”). Opening one is read-only: apply actions are disabled,
  Copy and Jump still work, and *Back to current* returns to the live thread.
  Each entry can be deleted after a confirmation. The 20 most recent threads per
  chapter are kept; opening a chapter whose thread was last active over 24 hours
  ago starts a fresh one.
- **Empty state:** suggestion chips for “Ask me questions”, “Check for missing
  sources”, “Check the argument” and “Write short-form hooks”.
- **Input:** a context chip showing *Selection · ¶N* or *Whole chapter*,
  placeholder “Ask about this chapter…”, Enter to send, Shift+Enter for a new
  line, and a stop button while a request runs. A second request waits in a
  queue instead of being dropped.
- **Replies:** structured cards — Text, Edit, Insert, Issue, Questions and
  Options. Edit, Insert, Issue and Options cards can apply their change, jump to
  the paragraph, or be rejected; settled cards (Applied, Rejected, Out of date)
  collapse to one line and reopen when clicked.
- **Right-click and ⌘J:** Ask me questions, Tighten, Clarify and Expand open the
  panel and send a request for the captured selection. Rewrites come back as
  Edit or Options cards with Accept / Reject. Copy, Cut, Paste and Speak are in
  the same menu.

Rules for every request:

- **Context:** the outline and synopsis, plus the selection when there is one,
  plus the last 16 messages of the current conversation and a stored summary of
  earlier ones. Providers that may not receive the full manuscript only get the
  selection and outline. Messages from other conversations or chapters are never
  sent.
- **Undo:** applied AI edits are one undoable step, tagged `Origin::Ai`.
- **AI-use log:** accepted and rejected requests are recorded in `ai-log.jsonl`,
  without the text.
- **Provider:** the assistant uses the provider chosen in its header (Claude by
  default). Covers use the first configured image provider.

---

## Current status in the code

| Built | Not built yet |
| --- | --- |
| Write view: binder, editor, assistant actions in a single panel | Corkboard, Outline, Research, Ideas, Timeline, Codex, Sequence and Read aloud |

The design canvas has reference screens for:

- Write (light and dark)
- Corkboard
- The fiction and poem Write views
- AI settings
