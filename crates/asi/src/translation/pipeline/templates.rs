//! Session-local evidence. Values are learned only from complete, final
//! aligned requests. A synthesized result never trains another prediction.
use super::{Answer, Engine, Output, Part, Service};
use crate::alignment::{self, DecoderLinks};
use samp_text::{Document, Kind};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const LIMIT: usize = 32;
const MAX_ROWS: usize = 16;
const LIFETIME: Duration = Duration::from_secs(900);

#[derive(Default)]
pub(crate) struct Templates {
    anchors: VecDeque<(u16, String)>,
    patterns: VecDeque<Pattern>,
    plain: VecDeque<(u16, String, Option<Cuts>)>,
}

#[derive(Clone, Copy)]
struct Cuts {
    left: usize,
    right: usize,
    inner: bool,
}
#[derive(PartialEq, Eq)]
struct Shape {
    surface: u16,
    layout: Vec<(Kind, Option<String>)>,
}
struct Input {
    shape: Shape,
    fields: Vec<String>,
    styles: Vec<(Option<u32>, Kind)>,
}
struct Row {
    fields: Vec<String>,
    // Indexed by source run. Output order is independent.
    translated: Vec<String>,
    order: Vec<usize>,
}
struct Pattern {
    shape: Shape,
    rows: VecDeque<Row>,
    born: Instant,
    blocked: bool,
}
enum Plan {
    Full,
    Align,
    Replay(Row),
}

impl Templates {
    pub(crate) fn suggest(&mut self, surface: u16, anchor: String) {
        if self.anchors.len() >= LIMIT {
            self.anchors.pop_front();
        }
        self.anchors.push_back((surface, anchor));
    }
    fn pattern(&mut self, shape: &Shape) -> &mut Pattern {
        self.patterns.retain(|p| p.born.elapsed() < LIFETIME);
        if let Some(i) = self.patterns.iter().position(|p| p.shape == *shape) {
            let p = self.patterns.remove(i).unwrap();
            self.patterns.push_back(p);
        } else {
            if self.patterns.len() == LIMIT {
                self.patterns.pop_front();
            }
            self.patterns.push_back(Pattern {
                shape: Shape {
                    surface: shape.surface,
                    layout: shape.layout.clone(),
                },
                rows: Default::default(),
                born: Instant::now(),
                blocked: false,
            });
        }
        self.patterns.back_mut().unwrap()
    }

    // Pin the proposed split for the lifetime of a source observation.
    // Repeated draws must not request a different segmentation in flight.
    fn cuts(&mut self, surface: u16, text: &str) -> Option<Cuts> {
        if let Some((_, _, prior)) = self
            .plain
            .iter()
            .find(|(s, t, _)| *s == surface && t == text)
        {
            return *prior;
        }
        let words: Vec<_> = text.split_whitespace().collect();
        if !(3..=24).contains(&words.len()) {
            return None;
        }
        let mut best = None;
        let mut score = 1;
        for old in self
            .plain
            .iter()
            .filter(|(s, _, _)| *s == surface)
            .map(|(_, t, _)| t)
        {
            let other: Vec<_> = old.split_whitespace().collect();
            let prefix = words.iter().zip(&other).take_while(|(a, b)| a == b).count();
            let suffix = words
                .iter()
                .rev()
                .zip(other.iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            if prefix + suffix > score && prefix + suffix < words.len().min(other.len()) {
                let left = if prefix == 0 {
                    0
                } else {
                    words[prefix].as_ptr() as usize - text.as_ptr() as usize
                };
                let right = if suffix == 0 {
                    text.len()
                } else {
                    let final_word = words[words.len() - suffix - 1];
                    final_word.as_ptr() as usize - text.as_ptr() as usize + final_word.len()
                };
                if old.starts_with(&text[..left]) && old.ends_with(&text[right..]) {
                    score = prefix + suffix;
                    best = Some(Cuts {
                        left,
                        right,
                        inner: false,
                    });
                }
            }
            for i in 1..words.len() - 1 {
                for j in 1..other.len() - 1 {
                    let n = words[i..words.len() - 1]
                        .iter()
                        .zip(&other[j..other.len() - 1])
                        .take_while(|(a, b)| a == b)
                        .count();
                    if n <= score {
                        continue;
                    }
                    let anchor = format!(" {} ", words[i..i + n].join(" "));
                    if text.matches(&anchor).count() == 1 && old.matches(&anchor).count() == 1 {
                        let left = text.find(&anchor)?;
                        score = n;
                        best = Some(Cuts {
                            left,
                            right: left + anchor.len(),
                            inner: true,
                        });
                    }
                }
            }
        }
        if best.is_none() && crate::memory::assisted() {
            let mut candidates = self
                .anchors
                .iter()
                .filter(|(s, a)| *s == surface && text.matches(a).count() == 1);
            if let Some((_, a)) = candidates.next()
                && candidates.next().is_none()
            {
                let left = text.find(a)?;
                best = Some(Cuts {
                    left,
                    right: left + a.len(),
                    inner: true,
                });
            }
        }
        if self.plain.len() == 32 {
            self.plain.pop_front();
        }
        self.plain.push_back((surface, text.into(), best));
        best
    }

    fn input(&mut self, surface: u16, doc: &Document) -> Option<Input> {
        if doc.text().len() > 512 || doc.text().contains('/') {
            return None;
        }
        let mut color = None;
        let mut fields = Vec::<String>::new();
        let mut styles = vec![];
        let mut layout = vec![];
        let mut numeric = false;
        for (kind, text) in doc.spans() {
            match kind {
                Kind::Color(c) => {
                    color = Some(c);
                    continue;
                }
                Kind::Text if text.chars().any(char::is_alphabetic) => {}
                Kind::Literal if matches!(text, "|" | "[" | "]" | "»" | "«") => {}
                Kind::Number
                    if !numeric && text.bytes().all(|c| c.is_ascii_digit()) && text.len() <= 16 =>
                {
                    // Only marked or structurally enclosed integers. Amounts
                    // and counts inside prose can govern agreement.
                    if !fields
                        .last()
                        .is_some_and(|s| s.trim_end().ends_with(['#', '№', '[']))
                    {
                        return None;
                    }
                    numeric = true;
                }
                _ => return None,
            }
            fields.push(text.to_owned());
            styles.push((color, kind));
            layout.push((kind, (kind == Kind::Literal).then(|| text.to_owned())));
        }
        if fields.len() == 1 && styles[0].1 == Kind::Text {
            let text = fields.pop()?;
            let Cuts { left, right, inner } = self.cuts(surface, &text)?;
            layout.clear();
            for (slot, fixed) in [
                (&text[..left], !inner),
                (&text[left..right], inner),
                (&text[right..], !inner),
            ] {
                if slot.is_empty() {
                    continue;
                }
                if !slot.chars().any(char::is_alphabetic) {
                    return None;
                }
                fields.push(slot.into());
                layout.push((Kind::Text, fixed.then(|| slot.into())));
            }
            styles.resize(fields.len(), styles[0]);
        }
        if !(2..=10).contains(&fields.len())
            || !fields.iter().any(|f| f.chars().any(char::is_alphabetic))
        {
            return None;
        }
        if numeric {
            let i = styles.iter().position(|(_, k)| *k == Kind::Number)?;
            if fields
                .get(i + 1)
                .is_some_and(|s| !matches!(s.as_str(), "]" | "|" | "»"))
            {
                return None;
            }
            // Keep each numbered label's evidence independent.
            for (f, (_, fixed)) in fields.iter().zip(&mut layout) {
                if f.chars().any(char::is_alphabetic) {
                    *fixed = Some(f.clone());
                }
            }
        }
        Some(Input {
            shape: Shape { surface, layout },
            fields,
            styles,
        })
    }
}

impl Row {
    fn read(input: &Input, result: &str) -> Option<Self> {
        if result.len() > 1536 {
            return None;
        }
        let mut translated = vec![String::new(); input.fields.len()];
        let mut order = vec![];
        for (i, text) in alignment::decode(result, input.fields.len())? {
            let part = translated.get_mut(i)?;
            if order.last() != Some(&i) {
                if !part.is_empty() {
                    return None;
                }
                order.push(i);
            }
            part.push_str(text);
        }
        if order.len() != input.fields.len() {
            return None;
        }
        for (i, word) in translated.iter().enumerate() {
            let src = &input.fields[i];
            match input.styles[i].1 {
                Kind::Literal | Kind::Number if src != word => return None,
                Kind::Text
                    if !word.chars().any(char::is_alphabetic)
                        || word.contains(['|', '[', ']', '«', '»'])
                        || src.trim_end().ends_with(['#', '№'])
                            != word.trim_end().ends_with(['#', '№']) =>
                {
                    return None;
                }
                _ => {}
            }
        }
        Some(Self {
            fields: input.fields.clone(),
            translated,
            order,
        })
    }
    fn parts(&self, input: &Input) -> Option<Vec<Part>> {
        let runs: Vec<_> = self
            .order
            .iter()
            .map(|&i| (i, self.translated[i].clone()))
            .collect();
        let text: String = runs.iter().map(|(_, t)| t.as_str()).collect();
        let fields: Vec<_> = input.fields.iter().map(String::as_str).collect();
        if !crate::contract::valid_llm_text(&fields.concat(), &text) {
            return None;
        }
        alignment::present(&DecoderLinks(&runs), &fields, &text, &input.styles)
    }
    fn whole_words(&self) -> bool {
        let intact = |a: &str, b: &str| {
            !a.ends_with(char::is_alphabetic) || !b.starts_with(char::is_alphabetic)
        };
        self.fields.windows(2).all(|p| intact(&p[0], &p[1]))
            && self
                .order
                .windows(2)
                .all(|p| intact(&self.translated[p[0]], &self.translated[p[1]]))
    }
    fn same_except(&self, other: &Row, index: usize) -> bool {
        self.order == other.order
            && self.fields.iter().enumerate().all(|(i, f)| {
                i == index || (other.fields[i] == *f && other.translated[i] == self.translated[i])
            })
    }
}

impl Pattern {
    // Check every substitution against an independent controlled pair.
    // For simultaneous changes also require each pair of desired values
    // to have coexisted in a real response, never a synthesized row.
    fn predict(&self, fields: &[String]) -> Option<Row> {
        if self.rows.len() < 3 || self.rows.iter().any(|r| r.fields == fields) {
            return None;
        }
        let mut prediction: Option<Row> = None;
        'candidate: for base in &self.rows {
            let changed: Vec<_> = (0..fields.len())
                .filter(|&i| base.fields[i] != fields[i])
                .collect();
            if changed.len() > 1
                && (0..fields.len()).any(|i| {
                    (0..i).any(|j| {
                        !self
                            .rows
                            .iter()
                            .any(|r| r.fields[i] == fields[i] && r.fields[j] == fields[j])
                    })
                })
            {
                continue;
            }
            let mut translated = base.translated.clone();
            for &i in &changed {
                if self.shape.layout[i].0 == Kind::Number {
                    if changed.len() != 1 || !self.rows.iter().all(|r| base.same_except(r, i)) {
                        continue 'candidate;
                    }
                    translated[i] = fields[i].clone();
                    continue;
                }
                let mut examples = self.rows.iter().filter(|r| r.fields[i] == fields[i]);
                let Some(other) = examples.next() else {
                    continue 'candidate;
                };
                if examples.next().is_none()
                    || !self.rows.iter().any(|a| {
                        a.fields[i] == base.fields[i]
                            && self.rows.iter().any(|b| {
                                b.fields[i] == fields[i]
                                    && a.translated[i] != b.translated[i]
                                    && a.same_except(b, i)
                            })
                    })
                {
                    continue 'candidate;
                }
                translated[i] = other.translated[i].clone();
            }
            // Disagreement is reason to abstain, not evidence that a
            // particular wording is incorrect.
            if self.rows.iter().any(|r| {
                r.order != base.order
                    || fields
                        .iter()
                        .enumerate()
                        .any(|(j, f)| r.fields[j] == *f && r.translated[j] != translated[j])
            }) {
                return None;
            }
            if prediction
                .as_ref()
                .is_some_and(|p| p.translated != translated || p.order != base.order)
            {
                return None;
            }
            prediction = Some(Row {
                fields: fields.to_vec(),
                translated,
                order: base.order.clone(),
            });
        }
        prediction.filter(Row::whole_words)
    }

    fn plan(&mut self, fields: &[String]) -> Plan {
        if self.blocked {
            return Plan::Full;
        }
        self.predict(fields).map_or(Plan::Align, Plan::Replay)
    }
    fn observe(&mut self, row: Row) {
        if let Some(i) = self.rows.iter().position(|r| r.fields == row.fields) {
            self.rows.remove(i);
        }
        if self.rows.len() == MAX_ROWS {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
    }
    fn revoke(&mut self) {
        self.rows.clear();
        self.blocked = true;
    }
}

pub(super) fn render(doc: &Document, svc: &mut Service, surface: u16) -> Option<Output> {
    if !matches!(surface, 4 | 8 | 32 | 256) || svc.field.is_some() || !svc.supports_runs() {
        return None;
    }
    let input = svc.structure.templates.input(surface, doc)?;
    // A previous complete correction outranks every synthesized result.
    let whole = crate::memory::ticket(&svc.memory_route, true, svc.field, doc.text());
    if svc.cache.contains_key(doc.text()) {
        return None;
    }
    if let Some(t) = whole {
        match t.lookup() {
            crate::memory::Lookup::Hit(_) => return None,
            crate::memory::Lookup::Pending => return Some(Output::Pending),
            _ => {}
        }
    }
    let plan = svc
        .structure
        .templates
        .pattern(&input.shape)
        .plan(&input.fields);
    let key = format!("\x1e{}", input.fields.join("\x1f"));
    if !svc.rule_allowed(surface, &key) && matches!(plan, Plan::Replay(_)) {
        return None;
    }
    let ticket = crate::memory::ticket(&svc.memory_route, true, svc.field, &key);
    if ticket.is_some_and(|t| t.corrected()) {
        svc.structure.templates.pattern(&input.shape).revoke();
        return None;
    }
    if !svc.awaiting_row(&key) && ticket.is_some_and(|t| t.repeat()) {
        svc.structure.templates.pattern(&input.shape).revoke();
        svc.invalidate_row(&key);
        svc.invalidate_row(doc.text());
        return None;
    }
    match plan {
        Plan::Full => return None,
        Plan::Replay(prediction) => {
            // A real aligned answer wins over a hypothesis, including on
            // restart. Compare it locally without forcing a network miss.
            let exact = if let Some(value) = svc.cache.get(&key) {
                Some(value.to_owned())
            } else {
                match ticket.map(|t| t.lookup()) {
                    Some(crate::memory::Lookup::Hit(value)) => Some(value),
                    Some(crate::memory::Lookup::Pending) => return Some(Output::Pending),
                    _ => None,
                }
            };
            if let Some(t) = ticket {
                let visible = prediction
                    .order
                    .iter()
                    .map(|&i| prediction.translated[i].as_str())
                    .collect::<String>();
                t.offer(&key, exact.as_deref().unwrap_or(&visible), t);
            }
            if let Some(value) = exact {
                let pattern = svc.structure.templates.pattern(&input.shape);
                if let Some(row) = Row::read(&input, &value)
                    && let Some(parts) = row.parts(&input)
                {
                    if row.order != prediction.order || !row.whole_words() {
                        pattern.revoke();
                    } else if row.translated != prediction.translated {
                        // Different wording cannot disqualify an exact answer.
                        // Retain the conflicting observation to prevent mixing.
                        pattern.observe(row);
                    }
                    return Some(Output::Final(parts));
                }
                pattern.revoke();
                svc.invalidate_row(&key);
                return None;
            }
            return prediction.parts(&input).map(Output::Final);
        }
        _ => {}
    }
    if svc.awaiting_row(&key) {
        // Streamed rows can be shown before the verdict, but cannot train.
        return Some(
            svc.cache
                .get(&key)
                .and_then(|v| Row::read(&input, v))
                .and_then(|r| r.parts(&input))
                .map_or(Output::Pending, Output::Final),
        );
    }
    let result = match svc.query(&key, false) {
        Answer::Final(answer) => Some(answer.to_owned()),
        Answer::Failed => None,
        _ => return Some(Output::Pending),
    };
    if svc.awaiting_row(&key) {
        return Some(Output::Pending);
    }
    let row = result.as_deref().and_then(|s| Row::read(&input, s));
    let independent = svc.independent_row(&key);
    let pattern = svc.structure.templates.pattern(&input.shape);
    if let Some(row) = row
        && let Some(parts) = row.parts(&input)
    {
        if independent && row.whole_words() {
            pattern.observe(row);
        }
        return Some(Output::Final(parts));
    }
    pattern.revoke();
    svc.invalidate_row(&key);
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    use samp_text::Page;

    fn input(cache: &mut Templates, text: &str) -> Input {
        let doc = Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
        cache.input(8, &doc).unwrap()
    }
    fn observe(cache: &mut Templates, text: &str, answer: &str) {
        let doc = input(cache, text);
        let row = Row::read(&doc, answer).unwrap();
        assert!(row.parts(&doc).is_some());
        cache.pattern(&doc.shape).observe(row);
    }

    #[test]
    fn simultaneous_changes_need_witnesses_for_each_pair() {
        let mut cache = Templates::default();
        let layout = (0..7)
            .map(|i| {
                if i % 2 == 0 {
                    (Kind::Text, None)
                } else {
                    (Kind::Literal, Some("|".into()))
                }
            })
            .collect();
        let pattern = cache.pattern(&Shape { surface: 8, layout });
        let fields = |mask: u32| {
            (0..7)
                .map(|i| {
                    if i % 2 == 1 {
                        "|".to_string()
                    } else if mask & (1 << (i / 2)) != 0 {
                        "West Pier".into()
                    } else {
                        "Old Port".into()
                    }
                })
                .collect::<Vec<_>>()
        };
        for mask in [0, 1, 2, 4, 8, 3, 5, 6, 9, 10] {
            pattern.observe(Row {
                fields: fields(mask),
                translated: fields(mask),
                order: (0..7).collect(),
            });
        }
        assert!(pattern.predict(&fields(15)).is_none());
        pattern.observe(Row {
            fields: fields(12),
            translated: fields(12),
            order: (0..7).collect(),
        });
        assert!(pattern.predict(&fields(15)).is_some());
    }

    #[test]
    fn multiword_slots_in_every_position_follow_target_order() {
        use crate::contract::{Batch, BatchResult, Reply};
        use crate::pipeline::render;
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut svc, requests, replies) = crate::service::tests::ready_llm(8);
        let document = |s: &str| Document::new(s.as_bytes(), Page::Utf8, &[]).unwrap();
        for (src, out) in [
            (
                "Old Port|Sea Route|Stone Bridge",
                "4:Каменный мост\x1f3:|\x1f2:Морской путь\x1f1:|\x1f0:Старый порт",
            ),
            (
                "Old Port|Sea Route|North Gate",
                "4:Северные ворота\x1f3:|\x1f2:Морской путь\x1f1:|\x1f0:Старый порт",
            ),
            (
                "West Pier|Sea Route|North Gate",
                "4:Северные ворота\x1f3:|\x1f2:Морской путь\x1f1:|\x1f0:Западный причал",
            ),
            (
                "West Pier|Long Road|North Gate",
                "4:Северные ворота\x1f3:|\x1f2:Длинная дорога\x1f1:|\x1f0:Западный причал",
            ),
            (
                "West Pier|Long Road|Stone Bridge",
                "4:Каменный мост\x1f3:|\x1f2:Длинная дорога\x1f1:|\x1f0:Западный причал",
            ),
        ] {
            let doc = document(src);
            assert!(matches!(render(&doc, &mut svc, 8, false), Output::Pending));
            assert!(svc.poll());
            let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
            assert_eq!(batch.items.len(), 1);
            assert_eq!(crate::online::visible_key(&batch.items[0]), src);
            replies
                .send(
                    serde_json::to_string(&BatchResult {
                        id: batch.id,
                        commands: vec![],
                        fields: None,
                        replies: vec![Reply {
                            status: 2,
                            text: out.into(),
                            ..Default::default()
                        }],
                    })
                    .unwrap(),
                )
                .unwrap();
            assert!(svc.poll());
            assert!(matches!(render(&doc, &mut svc, 8, false), Output::Final(_)));
        }
        let shown = render(
            &document("Old Port|Long Road|Stone Bridge"),
            &mut svc,
            8,
            false,
        );
        assert_eq!(
            shown.tagged(0).unwrap(),
            "Каменный мост|Длинная дорога|Старый порт"
        );
        assert!(svc.poll());
        assert!(requests.try_recv().is_err());
        let next = "Old Port|New Coastal Road|Stone Bridge";
        assert!(matches!(
            render(&document(next), &mut svc, 8, false),
            Output::Pending
        ));
        assert!(svc.poll());
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(crate::online::visible_key(&batch.items[0]), next);
        let mut cache = std::mem::take(&mut svc.structure.templates);
        let combo = input(&mut cache, "Old Port|Long Road|Stone Bridge");
        let p = cache.pattern(&combo.shape);
        let Plan::Replay(row) = p.plan(&combo.fields) else {
            panic!("expected independent runs")
        };
        let shown = Output::Final(row.parts(&combo).unwrap()).tagged(0).unwrap();
        assert_eq!(shown, "Каменный мост|Длинная дорога|Старый порт");
        let unknown = input(&mut cache, "Old Port|New Coastal Road|Stone Bridge");
        assert!(matches!(
            cache.pattern(&unknown.shape).plan(&unknown.fields),
            Plan::Align
        ));
        // A conflicting translation for one unchanged neighbor vetoes reuse.
        observe(
            &mut cache,
            "West Pier|Long Road|Stone Bridge",
            "4:Другой мост\x1f3:|\x1f2:Длинная дорога\x1f1:|\x1f0:Западный причал",
        );
        assert!(matches!(
            cache.pattern(&combo.shape).plan(&combo.fields),
            Plan::Align
        ));
    }

    #[test]
    fn prefix_and_infix_numeric_links_are_checked_and_not_guessed() {
        for (label, response) in [
            (
                "[42] North Gate",
                "0:[\x1f1:42\x1f2:]\x1f3: Северные ворота",
            ),
            (
                "Road [42] North Gate",
                "0:Дорога \x1f1:[\x1f2:42\x1f3:]\x1f4: Северные ворота",
            ),
        ] {
            let mut cache = Templates::default();
            for id in ["1", "2", "3"] {
                observe(
                    &mut cache,
                    &label.replace("42", id),
                    &response.replace("42", id),
                );
            }
            let doc = input(&mut cache, label);
            assert!(matches!(
                cache.pattern(&doc.shape).plan(&doc.fields),
                Plan::Replay(_)
            ));
            assert!(Row::read(&doc, &response.replace("42", "43")).is_none());
        }
        let doc = Document::new(b"Wait 2 minutes", Page::Utf8, &[]).unwrap();
        assert!(Templates::default().input(8, &doc).is_none());
    }

    #[test]
    fn unmarked_changes_can_start_end_or_span_multiple_words_in_the_middle() {
        for (old, new, expected) in [
            (
                "South Entrance opens at noon",
                "North Side Gate opens at noon",
                vec!["North Side Gate", " opens at noon"],
            ),
            (
                "Go through East Gate to continue",
                "Go through Old Town Square to continue",
                vec!["Go through ", "Old Town Square", " to continue"],
            ),
            (
                "Go through East Gate",
                "Go through Old Town Square",
                vec!["Go through ", "Old Town Square"],
            ),
        ] {
            let mut t = Templates::default();
            let old = Document::new(old.as_bytes(), Page::Utf8, &[]).unwrap();
            assert!(t.input(8, &old).is_none());
            assert_eq!(input(&mut t, new).fields, expected);
            assert!(t.input(8, &old).is_none());
        }
    }

    #[test]
    fn repeated_unmarked_anchor_can_only_propose_a_complete_request() {
        let mut t = Templates::default();
        let first =
            Document::new(b"East Gate leads directly to Main Square", Page::Utf8, &[]).unwrap();
        assert!(t.input(8, &first).is_none());
        let next = input(&mut t, "North Pier leads directly to Central Bus Station");
        assert_eq!(
            next.fields,
            ["North Pier", " leads directly to ", "Central Bus Station"]
        );
        assert!(matches!(
            t.pattern(&next.shape).plan(&next.fields),
            Plan::Align
        ));
        assert!(Row::read(&next, "0:Северный причал\x1f1:выходит к вокзалу").is_none());
    }
}
