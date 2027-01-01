//! A service owns one session, direction and model. The engine receives
//! only decoded natural text or a structured alignment request.
#[path = "pipeline/authoring_style.rs"]
mod authoring_style;
#[path = "pipeline/context.rs"]
mod context;
#[path = "pipeline/paint.rs"]
mod paint;
#[path = "pipeline/templates.rs"]
pub(crate) mod templates;

use crate::{service::Service, structure::Observer};
use samp_text::{Document, Kind, conversation::Turn};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    None,
    Colors,
    ColorsAndIntegers,
    Llm,
}

pub enum Answer<'a> {
    Pending,
    Preview(String),
    Final(&'a str),
    Failed,
}
pub trait Engine {
    // Engines without explicit language metadata keep the original result.
    fn languages(&self) -> (&str, &str) {
        ("", "")
    }
    fn surface(&mut self, _source: u16) {}
    fn field(&self) -> Option<crate::contract::Field> { None }
    fn set_field(&mut self, _field: Option<crate::contract::Field>) {}
    fn template(&mut self,_doc:&Document,_surface:u16)->Option<Output>{None}
    fn query(&mut self, text: &str, live: bool) -> Answer<'_>;
    /// Only engines with a validated single-reply context input may opt in.
    /// A contextual cache includes the scope and the current source text.
    fn query_turn(&mut self, turn: &Turn<'_>) -> Answer<'_> {
        self.query(turn.current, false)
    }
    fn boundary(&mut self, _source: u16, _doc: &Document) -> Option<usize> {
        None
    }
    fn observer(&mut self) -> Option<&mut Observer> {
        None
    }
    fn preserve_styles(&self) -> bool {
        false
    }
    fn alignment(&self) -> Alignment {
        Alignment::None
    }
}
impl Engine for Service {
    fn languages(&self) -> (&str, &str) {
        // A per-surface provider can temporarily coexist with a fallback.
        // Do not infer the direction of a mixed result from its script.
        if self
            .paths
            .get(&self.selected)
            .is_some_and(|p| p.languages != self.languages)
        {
            return ("", "");
        }
        self.languages
    }
    fn field(&self) -> Option<crate::contract::Field> { self.field }
    fn set_field(&mut self, field: Option<crate::contract::Field>) { self.field = field; }
    fn surface(&mut self, source: u16) {
        crate::online::prepare_path(self, source);
    }

    fn preserve_styles(&self) -> bool {
        self.paths.contains_key(&self.selected) || self.remote.is_some()
    }
    fn template(&mut self, doc: &Document, surface: u16) -> Option<Output> {
        if let Some(worker) = self.paths.get_mut(&self.selected) {
            worker.selected = self.selected;
            worker.field = self.field;
            worker.fresh = self.fresh;
            return templates::render(doc, worker, surface);
        }
        templates::render(doc, self, surface)
    }

    fn query(&mut self, key: &str, live: bool) -> Answer<'_> {
        if self.path_errors.contains_key(&self.selected) && !self.local_fallback {
            // A worker startup failure is temporary. Keep the current draw
            // eligible for the route cooldown without replaying an editor action.
            return if live { Answer::Failed } else { Answer::Pending };
        }
        let use_path = self
            .paths
            .get(&self.selected)
            .is_some_and(|s| !self.local_fallback || !s.failed.contains(key));
        if use_path && self.paths[&self.selected].ready == false {
            return Answer::Pending;
        }
        if use_path {
            let worker = self.paths.get_mut(&self.selected).unwrap();
            worker.selected = self.selected;
            worker.fresh = self.fresh;
            worker.field = self.field;
            return worker.query(key, live);
        }
        if self.local_unavailable {
            return Answer::Failed;
        }
        if live { self.begin_draft(); }
        let mut ticket = if !live && self.memory_route != [0; 32] {
            crate::memory::ticket(&self.memory_route, self.memory_llm(), self.field, key)
        } else { None };
        if let Some(t) = ticket {
            self.check_scope(key, &t);
            if !self.awaiting_row(key) && t.repeat() {
                self.invalidate_row(key);
                ticket=crate::memory::ticket(&self.memory_route,self.memory_llm(),self.field,key);
            }
        }
        if self.failed.contains(key) { return Answer::Failed; }
        if let Some(t) = ticket && !self.cache.contains_key(key) {
            match t.lookup() {
                crate::memory::Lookup::Pending => return Answer::Pending,
                crate::memory::Lookup::Hit(value) if self.accept(key, &value) => {
                    self.cached_heading(key);
                    t.record(key,&value, true);
                    t.offer(key,&value,t);
                    // This answer is scoped to the current document. Do not
                    // insert it into the shared, text-only session map.
                    self.memory_answer = value;
                    return Answer::Final(&self.memory_answer);
                }
                crate::memory::Lookup::Hit(_) => t.reject(),
                crate::memory::Lookup::Miss => {}
            }
        }
        if live {
            if let Some(value) = self.draft(key) {
                return Answer::Preview(value);
            }
        } else {
            self.request_scoped(key,ticket);
            if ticket.is_some() && self.selected == 2 && self.cache.contains_key(key) {
                self.cached_heading(key);
            }
        }
        match self.cache.get(key) {
            Some(value) if self.paths.get(&self.selected).is_some_and(|p| p.supports_runs())
                && !crate::alignment::validate_llm(key, value) => Answer::Failed,
            Some(value) => {
                // Only a row that actually uses a streamed fragment must wait
                // for batch validation before entering display history.
                let pending = self.awaiting_row(key);
                self.history.provisional |= pending;
                if let Some(t)=ticket && !pending { t.offer(key,value,self.bound_ticket(key).unwrap_or(t)); }
                Answer::Final(value)
            },
            None => Answer::Pending,
        }
    }
    fn boundary(&mut self, source: u16, doc: &Document) -> Option<usize> {
        self.plan_boundary(source, doc)
    }
    fn observer(&mut self) -> Option<&mut Observer> {
        Some(&mut self.structure)
    }
    fn alignment(&self) -> Alignment {
        if let Some(worker) = self.paths.get(&self.selected) {
            return worker.alignment();
        }
        if self.remote.is_some() {
            return if self.supports_runs() { Alignment::Llm } else { Alignment::None };
        }
        if self.shared {
            Alignment::Colors
        } else {
            Alignment::ColorsAndIntegers
        }
    }
}

pub struct Part {
    pub kind: Kind,
    pub color: Option<u32>,
    pub text: String,
}
pub enum Output {
    Pending,
    Preview(String),
    Failed,
    Final(Vec<Part>),
}
impl Output {
    fn finish(mut self, doc: &Document, engine: &impl Engine) -> Self {
        if let Self::Final(parts) = &mut self {
            context::apply(engine.languages(), doc, parts);
            authoring_style::transfer(doc, parts);
        }
        self
    }
    pub fn needs_base(&self) -> bool {
        matches!(self, Self::Final(parts) if parts.windows(2).any(|p|p[0].color.is_some() && p[1].color.is_none()))
    }
    pub fn tagged(&self, base: u32) -> Option<String> {
        use std::fmt::Write;
        let Self::Final(parts) = self else {
            return None;
        };
        let mut out = String::new();
        let mut current = None;
        for part in parts {
            if current != part.color && !matches!(part.kind, Kind::Color(_)) {
                write!(out, "{{{:06X}}}", part.color.unwrap_or(base) & 0xffffff).ok()?;
            }
            current = part.color;
            out.push_str(&part.text);
        }
        Some(out)
    }
}
// Typing must bypass both remote route selection and any previously selected worker.
pub fn local_draft(doc: &Document, service: &mut Service, source: u16) -> Output {
    if service.remote.is_some() || service.local_unavailable {
        return Output::Failed;
    }
    service.selected = 0;
    render_with(doc, service, source, true, None).finish(doc, service)
}

fn field_break(kind: Kind, value: &str) -> bool {
    matches!(kind, Kind::Tab | Kind::Newline) || kind == Kind::Control && value.eq_ignore_ascii_case("~n~")
}

// A numeric value filling the rest of a labelled field is independent of
// the label. Keep the actual token on the native side, including its paint
// and punctuation. Never infer this boundary inside a sentence.
pub(crate) fn numeric_fields(doc: &Document) -> Vec<usize> {
    let mut ids = Vec::new();
    let mut label = false;
    let mut value = None;
    for (i,(kind,text)) in doc.spans().enumerate() {
        if field_break(kind,text) {
            ids.extend(value.take());
            label = false;
        } else if !matches!(kind,Kind::Color(_)) && !text.trim().is_empty() {
            value = (label && kind == Kind::Number).then_some(i);
            label = kind == Kind::Text && text.trim_end().ends_with([':', '：', '='])
                && text.chars().any(char::is_alphabetic);
        }
    }
    ids.extend(value);
    ids
}

pub fn render(doc: &Document, engine: &mut impl Engine, source: u16, live: bool) -> Output {
    engine.surface(if live && source == 0 { 64 } else { source });
    let saved = engine.field();
    if !live && saved.is_none() && engine.preserve_styles()
        && doc.spans().any(|(kind, value)| field_break(kind, value))
    {
        // Only group fields inside this observed document. Never transmit
        // client identifiers, pointers or an inferred chat relationship.
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(1);
        engine.set_field(Some(crate::contract::Field {
            document: NEXT.fetch_add(1, Ordering::Relaxed),
            role: crate::contract::Role::Body, row: 0, column: 0,
        }));
    }
    let _frame = crate::memory::frame(source, doc, engine.field(), live);
    let template = if !live {engine.template(doc,source)} else {None};
    let result = template.unwrap_or_else(||render_with(doc, engine, source, live, None)).finish(doc, engine);
    engine.set_field(saved);
    result
}

/// One complete unstyled utterance can carry separate conditioning data.
/// Structured fields and outgoing text keep the protected document path.
pub fn incoming(doc: &Document, engine: &mut impl Engine, turn: &Turn<'_>) -> Output {
    if turn.scope.is_none() {
        return render(doc, engine, 1, false);
    }
    let mut spans = doc.spans();
    if let Some((Kind::Text, body)) = spans.next()
        && spans.next().is_none()
        && body == turn.current
        && body.trim() == body
        && !body.starts_with('/')
        && body.chars().any(char::is_alphabetic)
    {
        return match engine.query_turn(turn) {
            Answer::Final(text) => Output::Final(vec![Part {
                kind: Kind::Text,
                color: None,
                text: text.to_owned(),
            }]),
            Answer::Failed => Output::Failed,
            _ => Output::Pending,
        }
        .finish(doc, engine);
    }
    render(doc, engine, 1, false)
}

// Assemble the raw model output before projecting the source's style.
// An independent provider consumes only the final pair. Supplying one
// bypasses decoder attention for styled phrases on every device.
fn render_with(
    doc: &Document,
    engine: &mut impl Engine,
    source: u16,
    live: bool,
    provider: Option<&dyn crate::alignment::AlignmentEngine>,
) -> Output {
    let mode = engine.alignment();
    let llm = mode == Alignment::Llm;
    let incoming = llm && !live && !matches!(source, 64 | 128);
    if !incoming && doc
        .spans()
        .find(|(kind, text)| !matches!(kind, Kind::Color(_)) && !text.trim().is_empty())
        .is_some_and(|(_, text)| text.trim_start().starts_with('/'))
    {
        return Output::Failed;
    }
    let split = if live || provider.is_some() {
        None
    } else {
        engine.boundary(source, doc)
    };
    // Native GTA counters change faster than an online reply can arrive.
    // Keep them in the document so the same phrase can replay with new values.
    let dialog = mode == Alignment::Llm && source == 2 && !live;
    let mut spans: Vec<(Kind, &str)> = Vec::new();
    let mut palette = paint::Palette::default();
    let mut offset = 0;
    let values = if incoming && source != 16 { numeric_fields(doc) } else { Vec::new() };
    for (i, (kind, text)) in doc.spans().enumerate() {
        offset += text.len();
        if source == 16 && kind == Kind::Control && samp_text::glyphs::is_paint(text) {
            spans.push((palette.register(text), text));
            continue;
        }
        // A model sees one phrase per style, including authored numeric tokens.
        // Keep the source document typed for local translation and validation.
        let phrase = kind == Kind::Text || (kind == Kind::Number && values.binary_search(&i).is_err())
            || kind == Kind::Literal && matches!(text, "[" | "]");
        if (llm && source != 16 && phrase)
            || (incoming && matches!(kind, Kind::Text | Kind::Command | Kind::Name | Kind::Literal))
        {
            if let Some((Kind::Text, previous)) = spans.last_mut() {
                let start = offset - text.len() - previous.len();
                *previous = &doc.text()[start..offset];
            } else {
                spans.push((Kind::Text, text));
            }
        } else {
            spans.push((kind, text));
        }
    }
    // An editable draft has no renderer base color. Use aligned requests for
    // plain contextual numbers only, never synthesize formatting on send.
    let align = mode != Alignment::None
        && (!live || !spans.iter().any(|(k, _)| matches!(k, Kind::Color(_))));
    let integers = (align && mode == Alignment::ColorsAndIntegers) || (!live && provider.is_some());
    // Rendering restarts at the first cell after each miss. If even the
    // independent plain cells cannot coexist, polling would evict the start
    // of the document forever. Repeated cells only need one cache entry.
    if spans.len() > 2 * crate::service::ANSWER_COUNT {
        let mut keys = std::collections::HashSet::new();
        for cell in spans.split(|(kind, _)| {
            !matches!(kind, Kind::Text | Kind::Color(_)) && !(integers && *kind == Kind::Number)
        }) {
            if let [(Kind::Text, text)] = cell
                && text.chars().any(char::is_alphabetic)
                && keys.insert(text.trim())
                && keys.len() > crate::service::ANSWER_COUNT
            {
                return Output::Failed;
            }
        }
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut color = None;
    let mut pos = 0;
    let mut end = 0;
    let mut protected_until = 0;
    let mut pending = false;
    while pos < spans.len() {
        // A cell may contain several styles. Protected nodes terminate the
        // model request and retain the source color regardless of reordering.
        // Outside a sentence, a space can carry the preceding value's
        // color. It is not a second style for the next translated word.
        if pos >= end && spans[pos].0 == Kind::Text && spans[pos].1.trim().is_empty() {
            parts.push(Part {
                kind: Kind::Text,
                color,
                text: spans[pos].1.to_owned(),
            });
            pos += 1;
            continue;
        }
        if pos >= end {
            end = pos;
            // A separately styled list marker is decoration, including the
            // dot after a protected ordinal. Keep its native paint and space.
            if !live && engine.preserve_styles() {
                let mut i = pos;
                let mut paint = color;
                while let Some(&(Kind::Color(c), _)) = spans.get(i) {
                    paint = Some(c);
                    i += 1;
                }
                if let Some(&(Kind::Text, marker)) = spans.get(i)
                    && !marker.chars().any(char::is_alphanumeric)
                    && matches!(spans.get(i+1), Some((Kind::Color(_), _)))
                {
                    parts.push(Part { kind: Kind::Text, color: paint, text: marker.into() });
                    color = paint;
                    pos = i + 1;
                    continue;
                }
            }
            while end < spans.len()
                && (matches!(spans[end].0, Kind::Text | Kind::Color(_))
                    || (integers
                        && end >= protected_until
                        && spans[end].0 == Kind::Number
                        && crate::alignment::contextual_integer(&spans, end)))
            {
                end += 1;
            }
            // A color change for a protected value can follow a space
            // with its own style. Keep both outside the translated phrase.
            let mut boundary = end;
            while boundary > pos {
                match spans[boundary - 1] {
                    (Kind::Color(c), _) if paint::native(c) => end = boundary - 1,
                    (Kind::Color(_), _) => {}
                    (Kind::Text, s) if s.trim().is_empty() => end = boundary - 1,
                    _ => break,
                }
                boundary -= 1;
            }
            let group = &spans[pos..end];
            let mut last = color;
            let mut first = None;
            let mut mixed = false;
            let mut fields = 0;
            let mut numbered = false;
            for &(kind, value) in group {
                if let Kind::Color(c) = kind {
                    last = Some(c);
                } else {
                    numbered |= kind == Kind::Number;
                    if !value.trim().is_empty() {
                        mixed |= *first.get_or_insert(last) != last;
                    }
                    fields += 1;
                }
            }
            if align
                && provider.is_none()
                && (mixed || numbered || split.is_some())
                && let Some(runs) = crate::alignment::styled(doc, engine, group, color, split)
            {
                if runs.is_empty() {
                    if live { return Output::Pending; }
                    pending = true;
                    pos = end;
                    color = last;
                    continue;
                }
                color = last;
                parts.extend(runs);
                pos = end;
                continue;
            }
            if numbered && provider.is_none() {
                // An invalid or unsupported numeric link protects the numbers
                // in this group. Retry the surrounding phrases with normal
                // style alignment instead of translating each color separately.
                protected_until = end;
                end = pos;
                continue;
            }
            // Never translate independent fragments just because styles changed.
            // A string-only backend can display a whole sentence in the native
            // base color. Outgoing text cannot silently lose authored styles.
            if fields > 1 {
                if mixed && (live || engine.preserve_styles() || last.is_some_and(paint::native)) {
                    if dialog {
                        // A rejected run map invalidates only this field. Keep its
                        // original spans and continue collecting the other rows.
                        for &(kind, text) in group {
                            if let Kind::Color(c) = kind {
                                color = Some(c);
                            }
                            parts.push(Part { kind, color, text: text.to_owned() });
                        }
                        pos = end;
                        continue;
                    }
                    return Output::Failed;
                }
                let phrase: String = group
                    .iter()
                    .filter(|(k, _)| matches!(k, Kind::Text | Kind::Number))
                    .map(|(_, v)| *v)
                    .collect();
                if phrase.chars().any(char::is_alphabetic) {
                    let text = match engine.query(phrase.trim(), live) {
                        Answer::Final(value) => format!(
                            "{}{}{}",
                            &phrase[..phrase.len() - phrase.trim_start().len()],
                            value,
                            &phrase[phrase.trim_end().len()..]
                        ),
                        Answer::Failed if numbered => {
                            protected_until = end;
                            end = pos;
                            continue;
                        }
                        Answer::Failed if dialog => phrase.clone(),
                        Answer::Failed => return Output::Failed,
                        Answer::Pending if !live => {
                            pending = true;
                            pos = end;
                            color = last;
                            continue;
                        }
                        _ => return Output::Pending,
                    };
                    if (mixed || numbered)
                        && let Some(provider) = provider
                    {
                        let mut styles = Vec::new();
                        let mut values = Vec::new();
                        let mut current = color;
                        for &(kind, value) in group {
                            if let Kind::Color(c) = kind {
                                current = Some(c);
                            } else {
                                styles.push((current, kind));
                                values.push(value);
                            }
                        }
                        if let Some(linked) =
                            crate::alignment::present(provider, &values, &text, &styles)
                        {
                            parts.extend(linked);
                            color = last;
                            pos = end;
                            continue;
                        }
                    }
                    if numbered {
                        protected_until = end;
                        end = pos;
                        continue;
                    }
                    parts.push(Part {
                        kind: Kind::Text,
                        color: if mixed { None } else { first.flatten() },
                        text,
                    });
                    color = last;
                    pos = end;
                    continue;
                }
            }
        }
        let (kind, part) = spans[pos];
        if field_break(kind, part) && let Some(mut field) = engine.field() {
            if kind != Kind::Tab {
                field.row += 1;
                field.column = 0;
            } else {
                field.column += 1;
            }
            engine.set_field(Some(field));
        }
        pos += 1;
        if let Kind::Color(c) = kind {
            color = Some(c);
        }
        let value = if kind == Kind::Text && part.chars().any(char::is_alphabetic) {
            let leading = &part[..part.len() - part.trim_start().len()];
            match engine.query(part.trim(), live) {
                Answer::Final(text) => format!("{leading}{text}{}", &part[part.trim_end().len()..]),
                Answer::Preview(text) if live => {
                    let mut out = String::new();
                    for v in parts {
                        out.push_str(&v.text);
                    }
                    out.push_str(leading);
                    out.push_str(&text);
                    return Output::Preview(out);
                }
                Answer::Failed if dialog => part.to_owned(),
                Answer::Failed => return Output::Failed,
                Answer::Pending if !live => {
                    pending = true;
                    continue;
                }
                _ => return Output::Pending,
            }
        } else {
            part.to_owned()
        };
        parts.push(Part {
            kind,
            color,
            text: value,
        });
    }
    if pending { Output::Pending } else {
        palette.restore(parts, doc).map_or(Output::Failed, Output::Final)
    }
}

#[cfg(test)]
#[path = "pipeline/tests.rs"]
mod tests;

// Offline scorer replay also runs without an installed model or CUDA.
#[cfg(test)]
#[path = "score_replay.rs"]
mod score_replay;
