//! Property tests: random edit sequences against a plain-string model.

use nugget_doc::{BlockKind, ChapterDoc, MarkKey, Origin};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Op {
    Insert { at: usize, text: String },
    Delete { at: usize, len: usize },
    Kind { at: usize, kind: usize },
    Mark { at: usize, len: usize, key: usize },
    Undo,
    Redo,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (any::<usize>(), "[a-zé ọ\n]{1,6}").prop_map(|(at, text)| Op::Insert { at, text }),
        2 => (any::<usize>(), 0usize..8).prop_map(|(at, len)| Op::Delete { at, len }),
        1 => (any::<usize>(), 0usize..BlockKind::ALL.len()).prop_map(|(at, kind)| Op::Kind { at, kind }),
        1 => (any::<usize>(), 1usize..6, 0usize..4).prop_map(|(at, len, key)| Op::Mark { at, len, key }),
        1 => Just(Op::Undo),
        1 => Just(Op::Redo),
    ]
}

/// Snap a random number to a valid caret offset.
fn caret(text: &str, raw: usize) -> usize {
    let max = text.len() - 1;
    let mut at = raw % (max + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn end_from(text: &str, start: usize, len: usize) -> usize {
    let mut end = (start + len).min(text.len() - 1);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end.max(start)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn edits_match_string_model(ops in prop::collection::vec(op(), 1..40)) {
        let mut doc = ChapterDoc::new();
        let mut model = String::from("\n");
        let mut undo_active = false;
        for op in ops {
            let text = doc.text();
            match op {
                Op::Insert { at, text: ins } => {
                    let at = caret(&text, at);
                    doc.insert(at, &ins, Origin::User).unwrap();
                    if !undo_active { model.insert_str(at, &ins); }
                }
                Op::Delete { at, len } => {
                    let start = caret(&text, at);
                    let end = end_from(&text, start, len);
                    doc.delete(start..end, Origin::User).unwrap();
                    if !undo_active { model.replace_range(start..end, ""); }
                }
                Op::Kind { at, kind } => {
                    let at = caret(&text, at);
                    doc.set_block_kind(at..at, BlockKind::ALL[kind], Origin::User).unwrap();
                }
                Op::Mark { at, len, key } => {
                    let start = caret(&text, at);
                    let end = end_from(&text, start, len);
                    doc.toggle_mark(start..end, MarkKey::ALL[key], Origin::User).unwrap();
                }
                Op::Undo => { doc.undo().unwrap(); undo_active = true; }
                Op::Redo => { doc.redo().unwrap(); undo_active = true; }
            }
            let text = doc.text();
            // Invariants that must hold after every operation.
            prop_assert!(text.ends_with('\n'));
            let blocks = doc.blocks();
            let rebuilt: String = blocks.iter().map(|b| format!("{}\n", b.text)).collect();
            prop_assert_eq!(&rebuilt, &text);
            for b in &blocks {
                let covered: usize = b.spans.iter().map(|s| s.range.len()).sum();
                prop_assert_eq!(covered, b.text.len());
                prop_assert_eq!(&text[b.range.clone()], b.text.as_str());
            }
            if !undo_active {
                prop_assert_eq!(&text, &model);
            }
        }
    }

    #[test]
    fn undo_everything_restores_empty(ops in prop::collection::vec(op(), 1..25)) {
        let mut doc = ChapterDoc::new();
        for op in ops {
            let text = doc.text();
            match op {
                Op::Insert { at, text: ins } => { doc.insert(caret(&text, at), &ins, Origin::User).unwrap(); }
                Op::Delete { at, len } => {
                    let s = caret(&text, at);
                    doc.delete(s..end_from(&text, s, len), Origin::User).unwrap();
                }
                Op::Kind { at, kind } => {
                    let at = caret(&text, at);
                    doc.set_block_kind(at..at, BlockKind::ALL[kind], Origin::User).unwrap();
                }
                Op::Mark { at, len, key } => {
                    let s = caret(&text, at);
                    doc.toggle_mark(s..end_from(&text, s, len), MarkKey::ALL[key], Origin::User).unwrap();
                }
                Op::Undo | Op::Redo => {}
            }
            doc.break_undo_group();
        }
        while doc.undo().unwrap() {}
        prop_assert_eq!(doc.text(), "\n");
        prop_assert_eq!(doc.blocks()[0].kind, BlockKind::Paragraph);
    }

    #[test]
    fn snapshots_round_trip(ops in prop::collection::vec(op(), 1..20)) {
        let mut doc = ChapterDoc::new();
        for op in ops {
            let text = doc.text();
            if let Op::Insert { at, text: ins } = op {
                doc.insert(caret(&text, at), &ins, Origin::User).unwrap();
            }
        }
        let loaded = ChapterDoc::from_snapshot(&doc.export_snapshot().unwrap()).unwrap();
        prop_assert_eq!(loaded.blocks(), doc.blocks());
    }
}
