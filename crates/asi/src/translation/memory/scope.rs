//! Address a verified model answer, before paint, punctuation and local context.
//! The pipeline decides what belongs to the query. A contextual integer is
//! part of that query and must never be dropped while forming a cache key.
use crate::contract::{Field, Reference, Role, incoming_surface};
use samp_text::{Document, Kind};
use sha2::{Digest, Sha256};
use std::cell::Cell;

type Key = [u8; 32];

fn bytes(hash: &mut Sha256, value: &[u8]) {
    hash.update((value.len() as u64).to_le_bytes());
    hash.update(value);
}

thread_local! {
    static HISTORY: Cell<Option<Key>> = const { Cell::new(None) };
    static WINDOW: Cell<Option<Key>> = const { Cell::new(None) };
}

pub(crate) fn reset_history() {
    HISTORY.set(None);
}

fn chat_digest(rows: &[Reference]) -> Key {
    // The request excludes pending targets and can refill from older rows.
    // Commit to every eligible original, including separate native prefixes.
    let mut hash = Sha256::new();
    for row in rows {
        hash.update([u8::from(row.prefix.is_some())]);
        if let Some(prefix) = &row.prefix {
            bytes(&mut hash, prefix.as_bytes());
        }
        bytes(&mut hash, row.text.as_bytes());
    }
    hash.finalize().into()
}

pub(super) fn history() -> Key {
    HISTORY.get().unwrap_or_else(|| {
        let value = crate::online::with_chat_history(chat_digest);
        HISTORY.set(Some(value));
        value
    })
}

#[must_use]
pub(crate) struct Dialog(Option<Key>, std::marker::PhantomData<*mut ()>);

impl Drop for Dialog {
    fn drop(&mut self) {
        WINDOW.set(self.0);
    }
}

/// Scope independent cells to the caption and ordered column headings. The
/// runtime document number is a grouping token that changes between draws.
/// With no heading evidence require a match of the entire observed window.
pub(crate) fn dialog<'a>(fields: impl Iterator<Item = (Option<Field>, &'a [u8])>) -> Dialog {
    let mut headers = Vec::new();
    let mut full = Sha256::new();
    full.update(b"window");
    for (field, text) in fields {
        if let Some(field) = field {
            if matches!(field.role, Role::Title | Role::Header) && !text.is_empty() {
                headers.push((field.role as u8, field.column, text));
            }
            full.update([field.role as u8]);
            full.update((field.row as u64).to_le_bytes());
            full.update((field.column as u64).to_le_bytes());
        } else {
            full.update([u8::MAX]);
        }
        bytes(&mut full, text);
    }
    if !headers.is_empty() {
        headers.sort_unstable();
        full = Sha256::new();
        full.update(b"headings");
        for (role, column, text) in headers {
            full.update([role]);
            full.update((column as u64).to_le_bytes());
            bytes(&mut full, text);
        }
    }
    Dialog(
        WINDOW.replace(Some(full.finalize().into())),
        std::marker::PhantomData,
    )
}

#[derive(Clone, Copy)]
pub(super) struct Scope {
    surface: u16,
    field: Option<Field>,
    context: Option<Key>,
    history: Option<Key>,
}

impl Scope {
    pub(super) fn new(surface: u16, field: Option<Field>, doc: &Document) -> Option<Self> {
        if !incoming_surface(surface) || doc.spans().any(|(kind, _)| kind == Kind::Echo) {
            return None;
        }
        // Multiline fields can be siblings of a heading outside a native
        // dialog. GTA counters are never sent as part of the wording.
        let context = if surface == 2 && WINDOW.get().is_some() {
            WINDOW.get()
        } else if field.is_some()
            || doc.spans().any(|(kind, text)| {
                matches!(kind, Kind::Tab | Kind::Newline)
                    || kind == Kind::Control && text.eq_ignore_ascii_case("~n~")
            })
        {
            let mut hash = Sha256::new();
            hash.update(b"document");
            let values = crate::pipeline::numeric_fields(doc);
            for (i, (kind, text)) in doc.spans().enumerate() {
                if kind == Kind::Number && (surface == 16 || values.binary_search(&i).is_ok()) {
                    hash.update([0]);
                } else {
                    hash.update([1]);
                    bytes(&mut hash, text.as_bytes());
                }
            }
            Some(hash.finalize().into())
        } else {
            None
        };
        Some(Self {
            surface,
            field,
            context,
            history: (surface == 1).then(history),
        })
    }

    pub(super) fn set_field(&mut self, field: Option<Field>) {
        self.field = field;
    }

    pub(super) fn history(&self) -> Option<Key> {
        self.history
    }

    pub(super) fn key(&self, route: &Key, llm: bool, query: &str) -> Option<Key> {
        if *route == [0; 32] || query.is_empty() || query.len() > crate::contract::LLM_INPUT_BYTES {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(b"answer-v1");
        hash.update(route);
        hash.update([u8::from(llm)]);
        if llm {
            hash.update(self.surface.to_le_bytes());
            if let Some(history) = self.history {
                hash.update(history);
            }
            hash.update([u8::from(self.context.is_some())]);
            if let Some(context) = self.context {
                hash.update(context);
            }
            if let Some(field) = self.field {
                hash.update([field.role as u8]);
                hash.update((field.column as u64).to_le_bytes());
                if field.role == Role::Body {
                    hash.update((field.row as u64).to_le_bytes());
                }
            } else {
                hash.update([u8::MAX]);
            }
        }
        // Preserve the actual query including run boundaries, commands and
        // any grammar-sensitive numbers. An independent model sees only this
        // fragment, so it can safely reuse it across incoming display paths.
        hash.update(query.as_bytes());
        Some(hash.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samp_text::Page;

    fn document(text: &str) -> Document {
        Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap()
    }

    fn field(role: Role, column: usize) -> Field {
        Field {
            document: 0,
            role,
            row: 1,
            column,
        }
    }

    #[test]
    fn only_incoming_documents_without_echoes_can_supply_keys() {
        let doc = document("Try again");
        let echo = doc.protect_echo(4..9, "ещё").unwrap();
        for surface in [0, 64, 128, 512, 3, 0xffff] {
            assert!(Scope::new(surface, None, &doc).is_none());
        }
        for surface in [1, 2, 4, 8, 16, 32, 256] {
            assert!(Scope::new(surface, None, &doc).is_some());
            assert!(Scope::new(surface, None, &echo).is_none());
        }
    }

    #[test]
    fn only_values_excluded_by_the_pipeline_can_change() {
        let first = Scope::new(8, None, &document("Saldo: $4,127")).unwrap();
        let second = Scope::new(16, None, &document("Saldo: $9,821")).unwrap();
        let cpu = |s: Scope, text| s.key(&[1; 32], false, text).unwrap();
        assert_eq!(cpu(first, "Saldo:"), cpu(second, "Saldo:"));
        assert_ne!(
            cpu(first, "Saldo:"),
            second.key(&[2; 32], false, "Saldo:").unwrap()
        );
        assert_ne!(
            cpu(first, "\x1eQuedan \x1f1\x1f minutos"),
            cpu(first, "\x1eQuedan \x1f5\x1f minutos")
        );
        let llm = |s: Scope, text| s.key(&[1; 32], true, text).unwrap();
        assert_ne!(llm(first, "Saldo: 4"), llm(first, "Saldo: 9"));
        assert_ne!(llm(first, "\x1eA\x1fBC"), llm(first, "\x1eAB\x1fC"));
        assert_ne!(llm(first, "Usa /motor"), llm(first, "Usa /luces"));
        assert_ne!(llm(first, "Saldo:"), llm(second, "Saldo:"));
        let counter = |value| Scope::new(16, None, &document(value)).unwrap();
        assert_eq!(
            llm(counter("Score\nTime: 45"), "Time:"),
            llm(counter("Score\nTime: 42"), "Time:")
        );
        assert_ne!(
            llm(counter("Score\nTime: 45"), "Time:"),
            llm(counter("Game\nTime: 45"), "Time:")
        );
    }

    #[test]
    fn dialog_keys_bind_headings_and_roles_without_storing_whole_inventories() {
        let title = Some(field(Role::Title, 0));
        let header = Some(field(Role::Header, 1));
        let cell = field(Role::Cell, 1);
        let source = document("Banco");
        let query = |f| {
            Scope::new(2, Some(f), &source)
                .unwrap()
                .key(&[2; 32], true, "Banco")
                .unwrap()
        };
        let rows = |name, column, price| [(title, name), (header, column), (Some(cell), price)];
        let _outer = dialog(rows(&b"City"[..], &b"Place"[..], &b"900"[..]).into_iter());
        let key = query(cell);
        assert_ne!(key, query(field(Role::Button, 1)));
        assert_ne!(key, query(field(Role::Cell, 2)));
        {
            let _new = dialog(rows(b"City", b"Place", b"1000").into_iter().rev());
            assert_eq!(
                key,
                query(Field {
                    row: 9,
                    document: 22,
                    ..cell
                })
            );
        }
        {
            let _new = dialog(rows(b"Furniture", b"Place", b"900").into_iter());
            assert_ne!(key, query(cell));
        }
        {
            let _new = dialog(rows(b"City", b"Name", b"900").into_iter());
            assert_ne!(key, query(cell));
        }
        assert_eq!(key, query(cell));
        let _no_heading = dialog([(Some(cell), &b"one"[..])].into_iter());
        let exact = query(cell);
        let _another = dialog([(Some(cell), &b"two"[..])].into_iter());
        assert_ne!(exact, query(cell));
    }

    #[test]
    fn conversation_commitment_is_ordered_and_keeps_native_prefixes_separate() {
        let row = |text: &str, prefix: &str| Reference {
            text: text.into(),
            prefix: Some(prefix.into()),
            field: None,
        };
        let mut rows = vec![row("Banco", "A"), row("yes", "B")];
        let initial = chat_digest(&rows);
        rows[0] = row("anco", "AB");
        assert_ne!(initial, chat_digest(&rows));
        rows[0] = row("Banco", "A");
        rows.reverse();
        assert_ne!(initial, chat_digest(&rows));
        let source = document("Banco");
        let mut first = Scope::new(1, None, &source).unwrap();
        assert_eq!(first.history(), Some(history()));
        first.history = Some(initial);
        let mut second = first;
        second.history = Some(chat_digest(&rows));
        let key = |scope: Scope, llm| scope.key(&[1; 32], llm, "Banco").unwrap();
        assert_eq!(key(first, false), key(second, false));
        assert_ne!(key(first, true), key(second, true));
        first.set_field(Some(field(Role::Body, 0)));
        assert_ne!(
            key(first, true),
            key(
                Scope {
                    field: None,
                    ..first
                },
                true
            )
        );
    }
}
