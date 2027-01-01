//! Adapt native GTA paint to the same aligned runs as RGB markup. The
//! palette is local to one document. Its keys never leave the renderer.
use super::{Kind, Part};

// RGB spans parsed by samp-text occupy exactly the low 24 bits.
const FIRST: u32 = 1 << 24;

#[derive(Default)]
pub(super) struct Palette<'a>(Vec<&'a str>);

pub(super) fn native(id: u32) -> bool {
    id >= FIRST
}

impl<'a> Palette<'a> {
    pub(super) fn register(&mut self, paint: &'a str) -> Kind {
        let id = FIRST + self.0.len() as u32;
        self.0.push(paint);
        Kind::Color(id)
    }

    pub(super) fn restore(self, parts: Vec<Part>, doc: &samp_text::Document) -> Option<Vec<Part>> {
        if self.0.is_empty() {
            return Some(parts);
        }
        let mut active = None;
        let mut out = Vec::with_capacity(parts.len() + self.0.len());
        for mut part in parts {
            if part.kind == Kind::Text && part.text.contains('~') {
                return None;
            }
            if super::field_break(part.kind, &part.text) {
                // A line break has no visible color. Only the next visible
                // run can require the previous line's inherited paint.
                part.color = None;
            } else if let Some(id) = part.color.filter(|&c| native(c)) {
                let paint = *self.0.get((id - FIRST) as usize)?;
                if matches!(part.kind, Kind::Color(_)) {
                    // This tag was outside an aligned phrase, e.g. a
                    // trailing reset before a key or a native counter.
                    part.kind = Kind::Control;
                } else if active != Some(id) {
                    out.push(Part {
                        kind: Kind::Control,
                        color: None,
                        text: paint.to_owned(),
                    });
                }
                active = Some(id);
                part.color = None;
            } else if active.is_some() {
                // A run that returns to the inherited color must be
                // representable in the active font. A space needs no ink.
                if part.color.is_some() {
                    active = None;
                } else if !part.text.trim().is_empty() {
                    let paint = doc.base_paint()?.code();
                    out.push(Part {
                        kind: Kind::Control,
                        color: None,
                        text: paint.to_owned(),
                    });
                    active = None;
                }
            }
            out.push(part);
        }
        Some(out)
    }
}
