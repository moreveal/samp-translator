//! Read-only conversion of one already copied R3-1 CMenu. No client pointers,
//! control writes, network payloads or assumptions about the active row.
use samp_text::{
    Page,
    glyphs::{Candidate, Profile, Reading, Surface},
    presentation::{Display, Field, Request, Snapshot},
};

// SAMP-API 0.3.7-R3-1/CMenu.h and sampapi.h, pack(1). The interaction
// block contains thirteen Windows BOOLs followed by three padding BOOLs.
const ROWS: usize = 12;
const COLUMNS: usize = 2;
const LINE: usize = 32;
const TITLE: usize = 1;
const ITEMS: usize = TITLE + LINE;
const HEADERS: usize = ITEMS + ROWS * COLUMNS * LINE;
const GEOMETRY: usize = HEADERS + COLUMNS * LINE;
const COLUMN_COUNT: usize = GEOMETRY + 4 * 4;
const INTERACTION: usize = COLUMN_COUNT + 1;
const LENGTHS: usize = INTERACTION + 16 * 4;
pub const SIZE: usize = LENGTHS + COLUMNS + 4; // trailing GTAREF

pub struct Menu {
    pub id: u8,
    pub position: [f32; 2],
    pub widths: [f32; COLUMNS],
    pub columns: u8,
    pub lengths: [u8; COLUMNS],
    pub enabled: bool,
    pub rows_enabled: [bool; ROWS],
    pub requests: Vec<Request>,
}

/// Call once per show or replacement, including reuse of an ID. The caller
/// supplies the current pool ID and Profile::select for its language setting.
/// On hide call Display::close_menu, on a session change call Display::clear.
/// A malformed field stays native. Invalid structure rejects the entire menu.
pub fn show(
    display: &mut Display,
    expected_id: u8,
    packed: &[u8],
    page: Page,
    profile: Option<Profile>,
    mut decide: impl FnMut(Candidate<'_>) -> Reading,
) -> Option<Menu> {
    display.close_menu();
    let bytes: &[u8; SIZE] = packed.try_into().ok()?;
    let id = bytes[0];
    let columns = bytes[COLUMN_COUNT];
    if id >= 128 || id != expected_id || !(1..=2).contains(&columns) {
        return None;
    }
    let word = |offset: usize| bytes[offset..offset + 4].try_into().unwrap();
    let coord = |n: usize| f32::from_le_bytes(word(GEOMETRY + n * 4));
    let position = [coord(0), coord(1)];
    if !position.iter().all(|n| n.is_finite()) {
        return None;
    }
    let mut widths = [0.; COLUMNS];
    let mut lengths = [0; COLUMNS];
    for column in 0..usize::from(columns) {
        let width = coord(column + 2);
        let length = bytes[LENGTHS + column];
        if !width.is_finite() || width <= 0. || usize::from(length) > ROWS {
            return None;
        }
        widths[column] = width;
        lengths[column] = length;
    }
    let allowed = |n: usize| u32::from_le_bytes(word(INTERACTION + n * 4)) != 0;
    let mut requests = Vec::new();
    let mut add = |field, start: usize| {
        let line = &bytes[start..start + LINE];
        let Some(end) = line.iter().position(|&b| b == 0) else {
            return;
        };
        let snapshot = Snapshot {
            field,
            surface: Surface::Menu,
            raw: &line[..end],
            page,
            profile,
            until: None,
        };
        if let Ok(Some(request)) = display.replace(snapshot, &mut decide) {
            requests.push(request);
        }
    };
    add(Field::MenuTitle, TITLE);
    for column in 0..columns {
        let c = usize::from(column);
        add(Field::MenuHeader(column), HEADERS + c * LINE);
        // The native row stride remains two cells even on a single-column menu.
        // A disabled item still has visible text and keeps its original index.
        for row in 0..lengths[c] {
            let offset = ITEMS + (usize::from(row) * COLUMNS + c) * LINE;
            add(Field::MenuCell { row, column }, offset);
        }
    }
    Some(Menu {
        id,
        position,
        widths,
        columns,
        lengths,
        enabled: allowed(0),
        rows_enabled: std::array::from_fn(|i| allowed(i + 1)),
        requests,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn fixture(columns: u8) -> [u8; 952] {
        let mut bytes = [0; 952];
        bytes[0] = 17;
        bytes[1..4].copy_from_slice(&[141, 97, 157]);
        bytes[33..37].copy_from_slice(b"Open");
        bytes[65..70].copy_from_slice(b"Price");
        bytes[737..741].copy_from_slice(b"Last");
        bytes[801..805].copy_from_slice(b"Item");
        bytes[833..837].copy_from_slice(b"Cost");
        for (i, value) in [30f32, 70., 120., 60.].iter().enumerate() {
            let offset = 865 + i * 4;
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[881] = columns;
        bytes[882] = 1;
        bytes[886] = 1;
        bytes[946] = 12;
        bytes[947] = 1;
        bytes
    }

    #[test]
    fn r3_classic_menu_keeps_native_indices_and_disabled_items() {
        let mut display = Display::default();
        let now = Instant::now();
        for columns in [1, 2] {
            let bytes = fixture(columns);
            let menu = show(
                &mut display,
                17,
                &bytes,
                Page::Cp1251,
                Profile::select(true, None),
                |candidate| candidate.russian_reading(),
            )
            .unwrap();
            assert_eq!(menu.id, 17);
            assert_eq!(menu.columns, columns);
            assert_eq!(menu.position, [30., 70.]);
            assert_eq!(menu.widths, [120., if columns == 1 { 0. } else { 60. }]);
            assert_eq!(menu.lengths, [12, columns - 1]);
            assert!(menu.enabled && menu.rows_enabled[0] && !menu.rows_enabled[11]);
            assert_eq!(menu.requests.len(), if columns == 1 { 4 } else { 6 });
            let title = &menu.requests[0];
            assert_eq!(title.document().raw(), &[141, 97, 157]);
            assert_eq!(title.document().text(), "Чай");
            let last = Field::MenuCell { row: 11, column: 0 };
            let request = menu.requests.iter().find(|r| r.field() == last).unwrap();
            assert_eq!(request.document().text(), "Last");
            assert!(display.complete(request, "Последний".into(), now));
            assert_eq!(display.replacement(last, now, |_| false), None);
            assert_eq!(display.replacement(last, now, |_| true), Some("Последний"));
            assert_eq!(bytes, fixture(columns));
            assert!(
                !menu
                    .requests
                    .iter()
                    .any(|r| r.field() == Field::MenuCell { row: 1, column: 0 })
            );
            assert_eq!(
                menu.requests
                    .iter()
                    .any(|r| r.field() == Field::MenuCell { row: 0, column: 1 }),
                columns == 2
            );
        }
    }

    #[test]
    fn r3_classic_menu_maps_every_cell_without_collapsing_equal_text() {
        let mut bytes = fixture(2);
        bytes[947] = 12;
        bytes[33..801].fill(0);
        for line in bytes[33..801].chunks_exact_mut(32) {
            line[..4].copy_from_slice(b"Same");
        }
        let mut display = Display::default();
        let menu = show(&mut display, 17, &bytes, Page::Cp1251, None, |_| {
            Reading::Plain
        })
        .unwrap();
        assert_eq!(menu.requests.len(), 27);
        let now = Instant::now();
        for request in menu.requests.iter().rev() {
            if let Field::MenuCell { row, column } = request.field() {
                assert!(display.complete(request, format!("Cell {row} {column}"), now));
            }
        }
        for row in 0..12 {
            for column in 0..2 {
                let field = Field::MenuCell { row, column };
                assert_eq!(
                    display.replacement(field, now, |_| true).unwrap(),
                    format!("Cell {row} {column}")
                );
            }
        }
    }

    #[test]
    fn r3_classic_menu_rejects_bad_shapes_and_stale_answers() {
        let mut display = Display::default();
        let open = |display: &mut Display, bytes: &[u8]| {
            show(display, 17, bytes, Page::Cp1251, None, |_| Reading::Plain)
        };
        let mut bytes = fixture(2);
        let first = open(&mut display, &bytes).unwrap();
        bytes[33..65].fill(b'x');
        let second = open(&mut display, &bytes).unwrap();
        assert_eq!(second.requests.len(), 5);
        let now = Instant::now();
        assert!(!display.complete(&first.requests[0], "late".into(), now));
        assert!(display.pending(&second.requests[0], now));
        assert!(open(&mut display, &bytes[..951]).is_none());
        assert!(!display.pending(&second.requests[0], now));
        for (offset, value) in [(0, 18), (881, 0), (881, 3), (946, 13), (947, 13)] {
            let mut bad = fixture(2);
            bad[offset] = value;
            assert!(open(&mut display, &bad).is_none());
        }
        bytes[877..881].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(open(&mut display, &bytes).is_none());
        bytes[881] = 1;
        assert!(open(&mut display, &bytes).is_some());
        display.close_menu();
    }
}
