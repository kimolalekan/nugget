#![allow(clippy::unwrap_used)]
use criterion::{Criterion, criterion_group, criterion_main};
use nugget_doc::{ChapterDoc, Origin};

fn typing(c: &mut Criterion) {
    let paragraph = "Curiosity rarely begins with ignorance. It begins with a little knowledge, just enough to notice that something is missing.\n";
    let mut base = ChapterDoc::new();
    for _ in 0..150 {
        let end = base.max_offset();
        base.insert(end, paragraph, Origin::Import).unwrap();
    }
    c.bench_function("type 1 char into a 3,000-word chapter", |b| {
        b.iter(|| {
            let at = base.max_offset() / 2;
            let at = (0..=at)
                .rev()
                .find(|i| base.text().is_char_boundary(*i))
                .unwrap_or(0);
            base.insert(at, "a", Origin::User).unwrap();
            base.snapshot();
        })
    });
}

criterion_group!(benches, typing);
criterion_main!(benches);
