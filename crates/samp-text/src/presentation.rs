//! Presentation state for GTA display fields. The caller owns native drawing,
//! selection, timing and geometry. Workers receive only immutable snapshots.
use crate::glyphs::{
    BasePaint, Candidate, Decoded, FontSession, Profile, Reading, Surface, decode, decode_with_fonts,
};
use crate::{Document, Error, Kind, Page};
use std::{collections::HashMap, sync::Arc, time::Instant};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Field {
    Global(u16),
    Personal(u16),
    GameText(u8),
    MenuTitle,
    MenuLabel(u32),
    MenuHeader(u8),
    MenuCell { row: u8, column: u8 },
}

pub struct Snapshot<'a> {
    pub field: Field,
    pub surface: Surface,
    pub raw: &'a [u8],
    pub page: Page,
    pub profile: Option<Profile>,
    pub until: Option<Instant>,
}

#[derive(Clone)]
pub struct Request {
    field: Field,
    surface: Surface,
    source: Arc<Decoded>,
}

impl Request {
    pub fn document(&self) -> &Document {
        self.source.document()
    }

    pub fn field(&self) -> Field {
        self.field
    }
}

struct Entry {
    source: Arc<Decoded>,
    until: Option<Instant>,
    result: Option<String>,
}

/// One owner per connection and translation configuration. Clear before
/// switching servers, directions or models, even when a server reuses IDs.
#[derive(Default)]
pub struct Display {
    active: HashMap<Field, Entry>,
}

impl Display {
    pub fn clear(&mut self) {
        self.active.clear();
    }

    pub fn hide(&mut self, field: Field) {
        self.active.remove(&field);
    }

    pub fn close_menu(&mut self) {
        self.active.retain(|field, _| {
            !matches!(
                field,
                Field::MenuTitle | Field::MenuHeader(_) | Field::MenuCell { .. }
            )
        });
    }

    /// Call on show, replacement or changed evidence, never on a repeated draw.
    /// The original deadline is absolute and must survive profile changes.
    pub fn replace(
        &mut self,
        snapshot: Snapshot<'_>,
        decide: impl FnMut(Candidate<'_>) -> Reading,
    ) -> Result<Option<Request>, Error> {
        self.replace_inner(snapshot, decide, None, None)
    }

    pub fn replace_russian(
        &mut self,
        snapshot: Snapshot<'_>,
        fonts: &mut FontSession,
    ) -> Result<Option<Request>, Error> {
        self.replace_screen(snapshot, Some(fonts), None)
    }

    pub fn replace_screen(
        &mut self,
        mut snapshot: Snapshot<'_>,
        fonts: Option<&mut FontSession>,
        base: Option<BasePaint>,
    ) -> Result<Option<Request>, Error> {
        if let Some(session) = &fonts {
            snapshot.profile = Some(session.fallback());
        }
        self.replace_inner(snapshot, |c| c.russian_reading(), fonts, base)
    }

    fn replace_inner(
        &mut self,
        snapshot: Snapshot<'_>,
        decide: impl FnMut(Candidate<'_>) -> Reading,
        fonts: Option<&mut FontSession>,
        base: Option<BasePaint>,
    ) -> Result<Option<Request>, Error> {
        let Snapshot {
            field,
            surface,
            raw,
            page,
            profile,
            until,
        } = snapshot;
        // Even a malformed replacement invalidates the previous translation.
        self.hide(field);
        if raw.is_empty() {
            return Ok(None);
        }
        if raw.len() > 4096 {
            return Err(Error::TooLong);
        }
        match (field, surface) {
            (Field::Global(0..=2047) | Field::Personal(0..=255), Surface::TextDraw { .. }) => {}
            (Field::GameText(_), Surface::GameText) if until.is_some() => {}
            (
                Field::MenuTitle
                | Field::MenuLabel(_)
                | Field::MenuHeader(0..=1)
                | Field::MenuCell {
                    row: 0..=11,
                    column: 0..=1,
                },
                Surface::Menu,
            ) => {}
            _ => return Ok(None),
        }
        let mut decoded = if matches!(field, Field::MenuLabel(_)) {
            Decoded::menu_label(raw)?
        } else {
            let Some(decoded) = decode_with_fonts(surface, raw, page, profile, decide, fonts)? else {
                return Ok(None);
            };
            decoded
        };
        if surface != Surface::Menu {
            decoded.document.base_paint = base;
        }
        let source = Arc::new(decoded);
        self.active.insert(
            field,
            Entry {
                source: source.clone(),
                until,
                result: None,
            },
        );
        Ok(Some(Request {
            field,
            surface,
            source,
        }))
    }

    /// Check before spending a worker slot and again when the result arrives.
    pub fn pending(&self, request: &Request, now: Instant) -> bool {
        self.active.get(&request.field).is_some_and(|entry| {
            Arc::ptr_eq(&entry.source, &request.source)
                && entry.until.is_none_or(|end| now < end)
                && entry.result.is_none()
        })
    }

    /// Only a final answer may replace a field. Presentation checks are local
    /// to the current draw, since the renderer can change dimensions mid-frame.
    pub fn complete(&mut self, request: &Request, value: String, now: Instant) -> bool {
        if !self.pending(request, now)
            || value.len() > 4096
            || value.trim().is_empty()
            || value.contains('\0')
        {
            return false;
        }
        // A translation must never introduce a new native directive or key.
        let label = matches!(request.field, Field::MenuLabel(_));
        let translated = if label {
            Decoded::menu_label(value.as_bytes()).map(Some)
        } else {
            decode(request.surface, value.as_bytes(), Page::Utf8, None, |_| Reading::Plain)
        };
        let Ok(Some(translated)) = translated else { return false };
        let controls = |(kind, _): &(Kind, &str)| {
            matches!(
                kind,
                Kind::Control | Kind::Color(_) | Kind::Tab | Kind::Newline | Kind::Command
            ) || (label && *kind == Kind::Literal)
        };
        if !crate::glyphs::same_layout(request.document(), translated.document(), controls) {
            return false;
        }
        self.active.get_mut(&request.field).unwrap().result = Some(value);
        true
    }

    /// None delegates the entire call to the original renderer. Only the
    /// text argument changes. Never start a second native drawing operation.
    pub fn replacement(
        &self,
        field: Field,
        now: Instant,
        fits: impl FnOnce(&str) -> bool,
    ) -> Option<&str> {
        let entry = self.active.get(&field)?;
        if entry.until.is_some_and(|end| now >= end) {
            return None;
        }
        let value = entry.result.as_deref()?;
        fits(value).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn snapshot(field: Field, surface: Surface, raw: &[u8]) -> Snapshot<'_> {
        Snapshot {
            field,
            surface,
            raw,
            page: Page::Utf8,
            profile: None,
            until: None,
        }
    }

    #[test]
    fn replacement_expiry_and_reconnect() {
        let start = Instant::now();
        let end = start + Duration::from_secs(2);
        let mut display = Display::default();
        let field = Field::GameText(2);
        let show = || Snapshot {
            until: Some(end),
            ..snapshot(field, Surface::GameText, b"~r~Wait~n~~k~~PED_SPRINT~")
        };
        let old = display
            .replace(show(), |_| Reading::Plain)
            .unwrap()
            .unwrap();
        assert!(display.replacement(field, start, |_| true).is_none());
        let current = display
            .replace(show(), |_| Reading::Plain)
            .unwrap()
            .unwrap();
        let output = "~r~Ждите~n~~k~~PED_SPRINT~";
        assert!(!display.pending(&old, start));
        assert!(display.pending(&current, start));
        assert!(!display.pending(&current, end));
        assert!(!display.complete(&old, output.into(), start));
        assert!(!display.complete(&current, "~g~Wait".into(), start));
        assert!(!display.complete(&current, output.replace("SPRINT", "JUMP"), start));
        assert!(display.complete(&current, output.into(), end - Duration::from_millis(1)));
        assert!(!display.pending(&current, start));
        assert_eq!(display.replacement(field, start, |_| true), Some(output));
        assert!(display.replacement(field, end, |_| true).is_none());
        let late = display
            .replace(show(), |_| Reading::Plain)
            .unwrap()
            .unwrap();
        assert!(!display.complete(&late, output.into(), end));
        display.clear();
        display.replace(show(), |_| Reading::Plain).unwrap();
        assert!(!display.complete(&late, output.into(), start));
        assert!(
            display
                .replace(snapshot(field, Surface::GameText, b"untimed"), |_| {
                    Reading::Plain
                })
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn textdraw_namespaces_and_font_replacement() {
        let mut display = Display::default();
        let now = Instant::now();
        for font in 0..=3 {
            for field in [Field::Personal(7), Field::Global(7)] {
                let src = snapshot(field, Surface::TextDraw { font }, b"Taxi");
                let req = display.replace(src, |_| Reading::Plain).unwrap().unwrap();
                let value = format!("Такси {font}");
                assert!(display.complete(&req, value.clone(), now));
                assert_eq!(
                    display.replacement(field, now, |_| true),
                    Some(value.as_str())
                );
                assert!(display.replacement(field, now, |_| false).is_none());
            }
        }
        for font in [4, 5, 255] {
            let src = snapshot(Field::Global(7), Surface::TextDraw { font }, b"resource");
            assert!(display.replace(src, |_| unreachable!()).unwrap().is_none());
            assert!(
                display
                    .replacement(Field::Global(7), now, |_| true)
                    .is_none()
            );
            assert_eq!(
                display.replacement(Field::Personal(7), now, |_| true),
                Some("Такси 3")
            );
        }
        display.hide(Field::Personal(7));
        assert!(display.active.is_empty());
    }

    #[test]
    fn cell_identity_survives_reverse_completion_and_menu_reuse() {
        let mut display = Display::default();
        let now = Instant::now();
        for columns in [1, 2] {
            let mut fields = vec![Field::MenuTitle];
            for column in 0..columns {
                fields.push(Field::MenuHeader(column));
                fields.extend((0..12).map(|row| Field::MenuCell { row, column }));
            }
            let mut requests = Vec::new();
            for &field in &fields {
                let raw: &[u8] = if field == (Field::MenuCell { row: 2, column: 0 }) {
                    b""
                } else {
                    b"Price"
                };
                let input = snapshot(field, Surface::Menu, raw);
                let ticket = display.replace(input, |_| Reading::Plain).unwrap();
                assert_eq!(ticket.is_none(), raw.is_empty());
                if let Some(ticket) = ticket {
                    requests.push(ticket);
                }
            }
            for request in requests.iter().rev() {
                let value = format!("Цена {:?}", request.field());
                assert!(display.complete(request, value, now));
            }
            for &field in &fields {
                let value = display.replacement(field, now, |_| true);
                if field == (Field::MenuCell { row: 2, column: 0 }) {
                    assert!(value.is_none());
                } else {
                    assert_eq!(value.unwrap(), format!("Цена {field:?}"));
                }
            }
            display.close_menu();
            assert!(display.active.is_empty());
            assert!(!display.complete(&requests[0], "late".into(), now));
        }
    }
}
