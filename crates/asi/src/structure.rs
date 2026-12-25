//! Session-local evidence only. No classification of people, items or commands.
//! A candidate can request alignment. It cannot authorize skipping translation.
use samp_text::{Document, Kind};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};
const LIMIT: usize = 64;
const TTL: Duration = Duration::from_secs(90);
// Two distinct changes give a third example that can disprove a shared
// prefix. Even a confirmed boundary only requests full-sentence alignment.
const CHANGES: u8 = 2;
fn digest<T: Hash>(s: T) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
#[derive(Default)]
pub struct Observer {
    entries: VecDeque<Pattern>,
    #[cfg(test)]
    disabled: bool,
}
struct Pattern {
    key: u64,
    surface: u8,
    anchor: String,
    shape: Vec<String>,
    previous: Vec<String>,
    changed: Vec<u8>,
    recent: VecDeque<Vec<u64>>,
    seen: Instant,
    behavior: Behavior,
    // Observed correspondence of the constant side, never a translation cache.
    context: Option<u64>,
    dependent: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Behavior {
    Unknown,
    Preserved,
    Translated,
}
pub fn behavior(source: &str, aligned: Option<&str>) -> Behavior {
    match aligned {
        None => Behavior::Unknown,
        Some(v) if v.trim() == source.trim() => Behavior::Preserved,
        Some(_) => Behavior::Translated,
    }
}
impl Observer {
    #[cfg(test)]
    pub(crate) fn disabled() -> Self {
        Self {
            disabled: true,
            ..Default::default()
        }
    }

    // Stable document boundaries take precedence over a changing word count.
    // Find a common boundary from independent versions. Never assume a field count in prose.
    pub fn observe(&mut self, surface: u8, doc: &Document) -> Option<usize> {
        #[cfg(test)]
        if self.disabled {
            return None;
        }
        let now = Instant::now();
        if doc.text().len() > 1024 || doc.text().trim_start().starts_with('/') {
            return None;
        }
        let mut shape = Vec::new();
        let mut fields = Vec::<String>::new();
        let mut plain = String::new();
        let flush = |shape: &mut Vec<String>, fields: &mut Vec<String>, s: &mut String| {
            if !s.trim().is_empty() {
                shape.push("text".into());
                fields.push(s.trim().to_owned());
            }
            s.clear();
        };
        for (kind, text) in doc.spans() {
            match kind {
                Kind::Text | Kind::Literal | Kind::Name => plain.push_str(text),
                _ => {
                    flush(&mut shape, &mut fields, &mut plain);
                    if kind == Kind::Number {
                        shape.push(text.chars().filter(|c| !c.is_ascii_digit()).collect());
                        fields.push(text.to_string());
                    } else {
                        shape.push(text.into());
                    }
                }
            }
            if shape.len() > 32 {
                return None;
            }
        }
        flush(&mut shape, &mut fields, &mut plain);
        if shape.len() > 32 {
            return None;
        }
        let first = fields.first()?;
        let key = digest((surface, &shape));
        let observation: Vec<_> = fields.iter().map(digest).collect();
        self.entries.retain(|p| now.duration_since(p.seen) < TTL);
        let candidate = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.key == key
                    && p.surface == surface
                    && p.shape == shape
                    && p.previous.len() == fields.len()
            })
            .filter_map(|(i, p)| {
                let end = first
                    .chars()
                    .zip(p.anchor.chars())
                    .take_while(|(a, b)| a == b)
                    .map(|(c, _)| c.len_utf8())
                    .sum::<usize>();
                let boundary = if end == p.anchor.len()
                    && (first.len() == end || first[end..].starts_with(char::is_whitespace))
                {
                    end
                } else {
                    first[..end].rfind(char::is_whitespace)?
                };
                (boundary > 0).then_some((boundary, i))
            })
            .max();
        let mut pattern = if let Some((end, i)) = candidate {
            let mut p = self.entries.remove(i)?;
            if p.changed[0] > 0 && end < p.anchor.len() {
                p.changed[0] = 0;
            }
            if end < p.anchor.len() {
                p.context = None;
                p.dependent = false;
                p.behavior = Behavior::Unknown;
            }
            p.anchor.truncate(end);
            p
        } else {
            if self.entries.len() >= LIMIT {
                self.entries.pop_front();
            }
            Pattern {
                key,
                surface,
                anchor: first.clone(),
                behavior: Behavior::Unknown,
                context: None,
                dependent: false,
                shape,
                previous: fields.clone(),
                changed: vec![0; fields.len()],
                recent: VecDeque::new(),
                seen: now,
            }
        };
        if !pattern.recent.contains(&observation) {
            // A new combination of previously seen values is not fresh
            // evidence for either position. Equal values in distinct slots
            // must still have independent histories.
            for (i, n) in pattern.changed.iter_mut().enumerate() {
                if pattern.previous[i] != fields[i]
                    && !pattern.recent.iter().any(|row| row[i] == observation[i])
                {
                    *n = n.saturating_add(1);
                }
            }
            if pattern.recent.len() >= 32 {
                pattern.recent.pop_front();
            }
            pattern.recent.push_back(observation);
            pattern.seen = now;
        }
        // A replay contributes no new evidence. It still replaces the
        // current value, so a different value cannot inherit its behavior.
        if pattern.previous != fields {
            pattern.behavior = Behavior::Unknown;
            pattern.previous = fields;
        }
        let boundary = pattern.anchor.len();
        let split = (!pattern.dependent
            && pattern.changed[0] >= CHANGES
            && boundary < doc.text().len()
            && doc.text().starts_with(&pattern.anchor)
            && doc.text()[boundary..].starts_with(char::is_whitespace))
        .then_some(boundary);
        self.entries.push_back(pattern);
        split
    }
    pub fn aligned(
        &mut self,
        source: &str,
        boundary: usize,
        target: Option<&str>,
        context: &[&str],
    ) {
        if let Some(p) = self.entries.back_mut()
            && p.anchor.len() == boundary
            && p.previous.first().is_some_and(|s| s == source)
        {
            let evidence = behavior(&source[boundary..], target);
            // Preserve observed variation even when agreement changes.
            // A missing anchor or conflicting aligned translation vetoes
            // further adaptive requests for this shape until it expires.
            let fixed = digest(context);
            if target.is_none_or(|s| s.trim().is_empty())
                || context.is_empty()
                || context.iter().all(|s| s.trim().is_empty())
                || p.context.is_some_and(|previous| previous != fixed)
                || (p.behavior != Behavior::Unknown && p.behavior != evidence)
            {
                p.dependent = true;
            }
            p.context = Some(fixed);
            p.behavior = evidence;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn doc(s: &str) -> Document {
        Document::new(s.as_bytes(), samp_text::Page::Utf8, &[]).unwrap()
    }
    #[test]
    fn changed_layout_is_local() {
        let mut o = Observer::default();
        for tail in ["первое слово", "два слова", "много разных слов"]
        {
            o.observe(1, &doc(&format!("Вы получили {tail}")));
        }
        let base = doc("Вы получили очень важное сообщение");
        assert!(o.observe(1, &base).is_some());
        for other in [
            "Вы получили\tочень важное сообщение",
            "Вы получили {00ff00}очень важное сообщение",
            "[Канал] Вы получили очень важное сообщение",
            "Вы получили\nочень важное сообщение",
        ] {
            assert!(o.observe(1, &doc(other)).is_none());
        }
        assert!(o.observe(1, &base).is_some());
        assert!(o.observe(4, &base).is_none());
        for entry in &mut o.entries {
            entry.seen -= TTL;
        }
        assert!(o.observe(1, &base).is_none());
        assert_eq!(o.entries.len(), 1);
    }

    #[test]
    fn compare_change_thresholds_on_replayed_and_diverging_prefixes() {
        // The first pair shares a longer prefix than the following rows.
        // Multiple redraws and an exact replay supply no extra evidence.
        let rows = [
            "Вы получили золотое кольцо",
            "Вы получили золотое кольцо",
            "Вы получили золотое ожерелье",
            "Вы получили золотое кольцо",
            "Вы получили железную лопату",
            "Вы получили деревянную удочку",
            "Вы получили важное сообщение",
        ];
        let mut observer = Observer::default();
        let mut early = [0; 3];
        let mut usable = [0; 3];
        for line in rows {
            let actual = observer.observe(1, &doc(line));
            let p = observer.entries.back().unwrap();
            for threshold in 1..=3 {
                if p.changed[0] >= threshold {
                    if p.anchor == "Вы получили" {
                        usable[usize::from(threshold - 1)] += 1;
                    } else {
                        early[usize::from(threshold - 1)] += 1;
                    }
                }
            }
            if let Some(end) = actual {
                assert_eq!(&line[..end], "Вы получили");
            }
        }
        assert_eq!(early, [2, 0, 0]);
        assert_eq!(usable, [3, 2, 1]);
        assert_eq!(CHANGES, 2);
    }

    #[test]
    #[ignore = "session-local observer resource measurements"]
    fn replay_session_budget() {
        use std::mem::size_of;
        // Count allocated storage, including spare capacity and evidence
        // history. Allocator metadata and the input documents are external.
        fn retained(o: &Observer) -> usize {
            size_of::<Observer>()
                + o.entries.capacity() * size_of::<Pattern>()
                + o.entries
                    .iter()
                    .map(|p| {
                        p.anchor.capacity()
                            + p.changed.capacity()
                            + (p.shape.capacity() + p.previous.capacity()) * size_of::<String>()
                            + p.shape
                                .iter()
                                .chain(&p.previous)
                                .map(String::capacity)
                                .sum::<usize>()
                            + p.recent.capacity() * size_of::<Vec<u64>>()
                            + p.recent
                                .iter()
                                .map(|r| r.capacity() * size_of::<u64>())
                                .sum::<usize>()
                    })
                    .sum::<usize>()
        }
        // Same decoded updates for both paths. This isolates observer cost
        // from the renderer, worker and model cache.
        let updates: Vec<_> = (0..60)
            .rev()
            .flat_map(|tick| {
                (1..=30).map(move |i| doc(&format!("{} time 00:{tick:02}", "x".repeat(i))))
            })
            .collect();
        for mut observer in [Observer::disabled(), Observer::default()] {
            let mut timings = Vec::with_capacity(60);
            for frame in updates.chunks_exact(30) {
                let start = Instant::now();
                for row in frame {
                    assert_eq!(std::hint::black_box(observer.observe(2, row)), None);
                }
                timings.push(start.elapsed().as_nanos());
            }
            timings.sort_unstable();
            assert_eq!(observer.entries.len(), if observer.disabled { 0 } else { 30 });
            println!(
                "observer disabled={} 60x30 timers retained={} bytes p50={} ns p95={} ns per tick",
                observer.disabled, retained(&observer), timings[29], timings[56]
            );
        }
        let rows: Vec<_> = (0..LIMIT + 8)
            .flat_map(|i| {
                (0..40).map(move |revision| {
                    let variant = char::from(b'A' + revision % 26);
                    doc(&format!(
                        "{} value {variant}\t{revision}\t{revision}",
                        "x".repeat(i + 1)
                    ))
                })
            })
            .collect();
        let mut o = Observer::default();
        let mut samples = Vec::with_capacity(rows.len());
        for body in &rows {
            let start = Instant::now();
            std::hint::black_box(o.observe(2, body));
            samples.push(start.elapsed().as_nanos());
        }
        assert_eq!(o.entries.len(), LIMIT);
        assert!(o.entries.iter().all(|p| p.recent.len() == 32));
        samples.sort_unstable();
        println!(
            "observer: {} rows, {} retained bytes, p95 {} ns, max {} ns",
            rows.len(),
            retained(&o),
            samples[samples.len() * 95 / 100],
            samples.last().unwrap()
        );
        let entry = &rows[rows.len() - 1];
        assert!(o.observe(2, entry).is_some());
        o = Observer::default();
        assert!(o.observe(2, entry).is_none());
        assert_eq!(o.entries.len(), 1);
        assert!(o.entries.back().unwrap().changed.iter().all(|n| *n == 0));
    }

    #[test]
    #[ignore = "bounded layout comparison, synthetic fixture"]
    fn compare_layout_candidates() {
        // Compare an exact document shape with a permissive one-edit
        // subsequence filter. No inferred candidate may bypass translation.
        fn shape(d: &Document) -> Vec<Kind> {
            d.spans().map(|(k, _)| k).take(32).collect()
        }
        fn similar(a: &[Kind], b: &[Kind]) -> bool {
            let mut row = [0usize; 33];
            for x in a {
                let mut prev = 0;
                for (j, y) in b.iter().enumerate() {
                    let old = row[j + 1];
                    row[j + 1] = if x == y { prev + 1 } else { row[j].max(old) };
                    prev = old;
                }
            }
            a.len() + b.len() - 2 * row[b.len()] <= 1
        }
        let first = shape(&doc("{CC0000}Итого\t99$\nЧисло\t2"));
        let variants = [
            ("{CC0000}Итого\t100$\nЧисло\t21", true),
            ("{CC0000}Итого\t1$\nЧисло\t1", true),
            ("{CC0000}Итого\t\t100$\nЧисло\t21", false),
            ("Итого\t100$\nЧисло\t21", false),
            ("{00CC00}Итого\t100$\nЧисло\t21", false),
            ("{CC0000}Итого\t100$\nЧисло\t21\n", false),
        ]
        .map(|(s, want)| (shape(&doc(s)), want));
        for fuzzy in [false, true] {
            let mut errors = 0;
            let start = Instant::now();
            for _ in 0..10000 {
                for (other, want) in &variants {
                    let candidate = std::hint::black_box(other);
                    let accept = if fuzzy {
                        similar(&first, candidate)
                    } else {
                        &first == candidate
                    };
                    errors += usize::from(accept != *want);
                }
            }
            println!(
                "layout fuzzy={fuzzy} errors={}/6 ns_per_pair={}",
                errors / 10000,
                start.elapsed().as_nanos() / 60000
            );
            if !fuzzy {
                assert_eq!(errors, 0);
            }
        }
    }

    #[test]
    fn replay_does_not_inherit_aligned_behavior() {
        let mut o = Observer::default();
        let first = "Вы получили John Smith";
        for text in [first, "Вы получили John_Smith", "Вы получили moreveal"] {
            o.observe(1, &doc(text));
        }
        let latest = "Вы получили moreveal";
        o.aligned(
            latest,
            "Вы получили".len(),
            Some("moreveal"),
            &["You received"],
        );
        assert_eq!(o.entries.back().unwrap().behavior, Behavior::Preserved);
        o.observe(1, &doc(first));
        let p = o.entries.back().unwrap();
        assert_eq!(p.changed, [2]);
        assert_eq!(p.behavior, Behavior::Unknown);
        assert_eq!(p.previous, [first]);
        assert!(
            o.observe(1, &doc("Вы получили очень важное сообщение"))
                .is_some()
        );
        assert_eq!(o.entries.back().unwrap().behavior, Behavior::Unknown);
    }
    #[test]
    fn missing_value_alignment_vetoes_future_proposals() {
        for target in [None, Some("  ")] {
            let mut o = Observer::default();
            for text in ["Received one", "Received two", "Received three"] {
                o.observe(1, &doc(text));
            }
            let last = "Received four";
            let boundary = o.observe(1, &doc(last)).unwrap();
            o.aligned(last, boundary, target, &["Получено"]);
            assert_eq!(o.observe(1, &doc("Received five")), None);
        }
    }

    #[test]
    fn agreement_conflict_only_disables_the_current_shape() {
        let mut o = Observer::default();
        for tail in ["письмо", "пакет", "коробка"] {
            o.observe(1, &doc(&format!("Получено {tail}")));
        }
        let boundary = "Получено".len();
        o.aligned("Получено коробка", boundary, Some("box"), &["Received"]);
        assert_eq!(o.observe(1, &doc("Получено два письма")), Some(boundary));
        o.aligned(
            "Получено два письма",
            boundary,
            Some("two letters"),
            &["Were received"],
        );
        assert!(o.observe(1, &doc("Получено три письма")).is_none());
        let p = o.entries.back().unwrap();
        assert!(p.dependent && p.changed[0] >= 2);
        for tail in ["ключ", "пакет", "письмо"] {
            o.observe(4, &doc(&format!("Получено {tail}")));
        }
        assert!(o.observe(4, &doc("Получено значение")).is_some());
        assert!(o.observe(1, &doc("Получено значение")).is_none());
    }
    #[test]
    fn disabled_observer_and_changed_channels_are_isolated() {
        let mut disabled = Observer::disabled();
        let mut o = Observer::default();
        let samples = [
            "[Радио] Капитан John_Smith[152]: Всем собраться у участка!",
            "[Радио] Капитан John Smith[152]: Встреча: у ворот!",
            "{FF0000}[Радио] Капитан John Smith[152]: Встреча: у ворот!",
            "[Связь] Майор Жора[152]: Всем собраться у участка!",
            "Капитан: 서울에 도착했습니다",
            "Без префикса: отправка: готово",
        ];
        for s in samples {
            assert_eq!(disabled.observe(1, &doc(s)), None);
            o.observe(1, &doc(s));
            assert_eq!(o.entries.back().unwrap().behavior, Behavior::Unknown);
        }
        assert!(disabled.entries.is_empty());
        assert!(o.entries.len() >= 4);
    }
    #[test]
    fn combinations_do_not_confirm_independence() {
        let mut o = Observer::default();
        for row in [
            "First John Smith 5 5",
            "First John_Smith 5 5",
            "First John Smith 7 5",
            "First John_Smith 7 7",
        ] {
            assert!(o.observe(1, &doc(row)).is_none());
        }
        assert_eq!(o.entries.back().unwrap().changed, [1, 1, 1]);
        let text = "First это обычная фраза 7 5";
        let boundary = o.observe(1, &doc(text)).unwrap();
        assert_eq!(&text[..boundary], "First");
        assert_eq!(o.entries.back().unwrap().changed, [2, 1, 1]);
        assert_eq!(o.entries.back().unwrap().behavior, Behavior::Unknown);
    }
    #[test]
    fn changes_do_not_set_translation_policy() {
        let mut o = Observer::default();
        for _ in 0..100 {
            assert_eq!(o.observe(1, &doc("Вы передали John Smith 500$")), None);
        }
        o.observe(1, &doc("Вы передали moreveal 500$"));
        assert_eq!(o.entries.back().unwrap().changed, [1, 0]);
        o.observe(1, &doc("Вы передали moreveal 1500$"));
        assert_eq!(o.entries.back().unwrap().changed, [1, 1]);
        let input = doc("Вы передали [ABC] Destroyer 3000$");
        let i = o.observe(1, &input).unwrap();
        assert_eq!(&input.text()[i..], " [ABC] Destroyer 3000$");
        assert_eq!(o.entries.back().unwrap().changed, [2, 2]);
        assert!(o.observe(2, &input).is_none());
        for tail in ["деревянную удочку", "железную лопату", "золотое кольцо"]
        {
            o.observe(1, &doc(&format!("Вы получили {tail}")));
        }
        assert!(
            o.observe(1, &doc("Вы получили очень важное сообщение"))
                .is_some()
        );
        assert_eq!(behavior("новое", None), Behavior::Unknown);
        assert_eq!(behavior("one", Some(" one")), Behavior::Preserved);
        assert_eq!(behavior("один", Some("one")), Behavior::Translated);
        assert!(o.observe(1, &doc("Вы получили\tновое")).is_none());
        for i in 0..128 {
            o.observe(1, &doc(&format!("{} changed text", "X".repeat(i + 1))));
        }
        assert!(o.entries.len() <= LIMIT);
    }
}
