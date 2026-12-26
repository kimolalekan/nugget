<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/nugget/src/images/logos/nugget-logo-for-dark-backgrounds.svg">
  <source media="(prefers-color-scheme: light)" srcset="apps/nugget/src/images/logos/nugget-logo.svg">
  <img src="apps/nugget/src/images/logos/nugget-logo.svg" alt="Nugget logo" width="242" height="68">
</picture>

# 

A writing tool for authors: a calm rich-text editor for books, with structure
(parts, chapters, scenes, poems), templates for non-fiction, fiction and
poetry, AI assistance from the providers you choose, and export of the project
as a shareable `.nugget` package. Manuscript exporters (PDF, EPUB, DOCX,
Markdown) live in `crates/nugget-export` for later. Built in Rust on GPUI.

## Run it

Requires a recent stable Rust (1.95 or later) on macOS.

```sh
# The full app. Opens ~/Documents/Nugget/Why We Wonder.nugget (created on first run),
# or pass a project folder: cargo run -p nugget -- "path/to/Book.nugget"
cargo run -p nugget

# Just the editor, with a sample chapter
cargo run -p nugget-editor --example editor

# Tests for the UI-free crates
cargo test -p nugget-doc -p nugget-core -p nugget-ai -p nugget-export -p nugget-research -p nugget-platform

# Check that the UI-free crates stay UI-free
cargo xtask check-deps
```

## Build the app and disk image

```sh
b               # dist/Nugget.app for this Mac
cargo dmg                     # also dist/Nugget-<version>-arm64.dmg
cargo dmg --universal         # one app for Apple silicon and Intel
```

`--universal` needs both targets once:
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
`cargo bundle` and `cargo dmg` are aliases for `cargo xtask bundle` and
`cargo xtask dmg`. The icon is drawn from
`apps/nugget/src/images/logos/nugget-app-icon.svg` on every build.

Without a certificate the app is signed ad hoc: it runs on your Mac, and on
other Macs it opens after right-click › Open (or System Settings › Privacy &
Security › Open Anyway). To sign and notarize, set these before `cargo dmg`:

| Variable | Value |
| --- | --- |
| `NUGGET_SIGN_IDENTITY` | `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | Apple account email |
| `APPLE_TEAM_ID` | 10-character team id |
| `APPLE_APP_PASSWORD` | app-specific password from account.apple.com |

GitHub Actions (`.github/workflows/build.yml`) runs the tests on every push
and pull request, builds a universal disk image on `main`, and attaches it to
a GitHub release when you push a tag such as `v0.2.0`. The same values go in
the repository's Actions secrets, plus `MACOS_CERTIFICATE` (the .p12,
base64) and `MACOS_CERTIFICATE_PASSWORD`.

The first build compiles GPUI and Typst and takes a while; later builds are quick.

## Using the app

| Keys | Action |
| --- | --- |
| ⌘B ⌘I ⌘U ⌘⇧X ⌘E | Bold, italic, underline, strikethrough, code |
| ⌘1 ⌘2 ⌘3 / ⌘0 | Heading levels / paragraph |
| ⌘⇧8 ⌘⇧7 ⌘⇧T | Bullet, numbered, task list (⌘↩ ticks a task) |
| ⌘⇧9 ⌘⇧P ⌘⇧↩ | Quote, poem lines, scene break |
| Tab / ⇧Tab, ⌘] ⌘[ | Indent / outdent lists |
| `# ` `- ` `1. ` `> ` `[ ] ` | Typed at a line start, become headings, lists, quotes, tasks |
| `***` then ↩ | Scene break |
| ⌘S, ⌘N | Save now (it also autosaves), new section after this one |
| ⌘L, ⌘, | Assistant panel, AI Providers |
| ⌘⇧S, ⌘⇧E, ⌘⇧L | Snapshot, export the project as a `.nugget` package, light/dark |

**AI setup.** Open *AI Providers* (⌘,) and paste a key for each provider you use;
keys go to the macOS Keychain. Use *Preferred models* to pick the provider and
model Nugget should use for text, cover images and voice. Voice providers
(ElevenLabs and Gemini Voice) are configured here; read aloud and spoken
previews are coming next. The defaults live in
`~/Library/Application Support/Nugget/ai.toml`, created on first run from
`crates/nugget-ai/providers.example.toml`. The assistant uses the preferred text
provider unless you choose another from its header. Every AI request that you
accept or reject is recorded (without the text) in the project's
`ai-log.jsonl`, for publisher disclosure.

## Local Read Aloud

In **Settings → Read aloud**, pick one of the local engines and click its
**Download** button. Downloads show progress and stay in Nugget’s application
data, outside the app bundle and books. No API key is needed; the book’s
Female/Male narrator setting chooses the voice.

- **Kokoro (local)** — about 330 MB, from the pinned Apache-2.0
  [Kokoro-82M model](https://huggingface.co/hexgrad/Kokoro-82M). Pick **US English**
  (Heart or Michael) or **British English** (Emma or George); both can be previewed.
- **Kitten (local)** — about 82 MB, from the pinned Apache-2.0
  [KittenTTS Mini 0.8 model](https://huggingface.co/KittenML/kitten-tts-mini-0.8).
  Voices are Bella (female, warm) and Jasper (male, narrator).
- **Pocket (local)** — about 237 MB, from the pinned
  [Pocket TTS model](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning).
  Voices are [Kyutai TTS voices](https://huggingface.co/kyutai/tts-voices) Fantine
  (female, reading) and Alba (male, reading), both CC-BY-4.0. Its reading speed
  follows the model’s natural pace.

All three run local CPU inference, skip expression tags, and reuse cached
clips. **System** and **Cloud** remain available as separate engine choices.

## Layout

```
apps/nugget          the app: workspace window, binder, assistant, AI providers
crates/nugget-doc    document model on Loro (no UI): blocks, marks, undo, Markdown/HTML
crates/nugget-editor the GPUI rich-text editor (ChapterEditor)
crates/nugget-core   projects, templates, saving, snapshots (git), search, AI-use log
crates/nugget-ai     providers (Anthropic + OpenAI-compatible, images, voice), prompts
crates/nugget-export PDF via Typst, EPUB 3, DOCX, Markdown, cover geometry (library only)
crates/nugget-research  research library, CSL-JSON (Zotero) import, citations
crates/nugget-platform  spellcheck (NSSpellChecker), Keychain, test fakes
templates/           non-fiction, fiction, poem, screenplay and audio & video templates (data, not code)
xtask/               cargo xtask check-deps | bundle | dmg | icon | fonts-catalogue
.github/workflows/   tests, universal disk image, releases on tags, weekly fonts catalogue
```

### How the document model works

A chapter is one Loro rich-text container. Blocks are separated by `\n` and a
block's kind (heading, quote, list, poem line…) is a mark on the newline that
ends it, the model Quill and Peritext use. Every edit is a plain text edit, so
splitting and merging blocks, undo and future sync are simple. Inline
formatting is ordinary text marks with expand rules (bold continues as you
type; links don't). Typing is grouped into undo steps by pauses; formatting,
pastes and AI edits are always their own step and tagged with their origin.

### How the editor works

`ChapterEditor` is one GPUI entity. It lays out every block as wrapped text
with GPUI's text system (cached per document version and width), paints
selection, caret, spellcheck squiggles and IME underlines, and implements
`EntityInputHandler`, so IME composition, dictation and the macOS character
palette work. Spellcheck results are cached per block, so only edited
paragraphs are re-checked.

## Status and next steps

Built and tested here: the document model (with property tests), projects,
templates, snapshots, search, AI providers and prompts, and all four export
formats in the library (the PDF test typesets a real file). The app's Export
action writes a `.nugget` package only. The editor and app type-check against
gpui-kit 0.12.

Not yet run on a Mac when this was written, so expect some first-run polish:

- `crates/nugget-platform/src/macos.rs` (spellcheck through AppKit) could not be
  compiled off a Mac. If it fails to build, make `system_spell_checker()`
  return `NoSpellChecker` while you fix it.
- Caret blink, visible-block-only layout for very long chapters, rich paste
  (HTML from Word/Docs), footnotes and comments are the next editor features.
- The binder doesn't yet support drag-and-drop or renaming in place.
- The cover studio, corkboard and fiction codex from the designs are not built yet.
