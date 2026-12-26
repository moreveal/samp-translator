//! Accept ordered changes to a confirmed GameText slot. The R3-1 SDK
//! declares a display call and a temporary buffer, but exposes no active
//! draw record. A provider must establish style, timing and visibility
//! independently before supplying these events. Never replay a display call.
use samp_text::{
    Error, Page,
    glyphs::{Candidate, Profile, Reading, Surface},
    presentation::{Display, Field, Request, Snapshot},
};
use std::time::{Duration, Instant};

pub(crate) enum Event<'a> {
    Show {
        raw: &'a [u8],
        shown_at: Instant,
        duration_ms: i32,
    },
    Hide,
}

/// Submit once per change, including identical re-shows. The caller must
/// preserve the original show time when reconsidering the font profile.
/// Only Display owns the active revision, deadline and optional result.
pub(crate) fn apply(
    display: &mut Display,
    style: u8,
    event: Event<'_>,
    now: Instant,
    page: Page,
    profile: Option<Profile>,
    decide: impl FnMut(Candidate<'_>) -> Reading,
) -> Result<Option<Request>, Error> {
    let field = Field::GameText(style);
    let Event::Show {
        raw,
        shown_at,
        duration_ms,
    } = event
    else {
        display.hide(field);
        return Ok(None);
    };
    let deadline = u64::try_from(duration_ms)
        .ok()
        .and_then(|ms| shown_at.checked_add(Duration::from_millis(ms)))
        .filter(|&end| shown_at <= now && now < end);
    if deadline.is_none() {
        display.hide(field);
        return Ok(None);
    }
    // R3-1 CGame::RefGameTextMessage has 256 bytes including the terminator.
    // Reject oversized snapshots rather than truncating a directive or glyph.
    if raw.len() >= 256 {
        display.hide(field);
        return Err(Error::TooLong);
    }
    display.replace(
        Snapshot {
            field,
            surface: Surface::GameText,
            raw,
            page,
            profile,
            until: deadline,
        },
        decide,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use samp_text::glyphs::SAN_LTD;

    fn event(
        display: &mut Display,
        style: u8,
        change: Event<'_>,
        now: Instant,
    ) -> Result<Option<Request>, Error> {
        apply(
            display,
            style,
            change,
            now,
            Page::Cp1251,
            Some(SAN_LTD),
            |c| c.russian_reading(),
        )
    }

    #[test]
    fn same_style_replacement_and_independent_overlapping_styles() {
        let mut display = Display::default();
        let start = Instant::now();
        let later = start + Duration::from_millis(700);
        let show = |shown_at| Event::Show {
            raw: b"~r~\x8da\x9d~w~ OK~n~Press ~k~~PED_SPRINT~ to run",
            shown_at,
            duration_ms: 1200,
        };
        let first = event(&mut display, 3, show(start), start).unwrap().unwrap();
        let other = event(&mut display, 1, show(start), later).unwrap().unwrap();
        let current = event(&mut display, 3, show(later), later).unwrap().unwrap();
        assert_eq!(
            current.document().text(),
            "~r~Чай~w~ OK~n~Press ~k~~PED_SPRINT~ to run"
        );
        let answer = "~r~Tea~w~ OK~n~Press ~k~~PED_SPRINT~ to run";
        assert!(!display.complete(&first, answer.into(), later));
        assert!(display.complete(&other, answer.into(), later));
        assert!(display.complete(&current, answer.into(), later));
        let end = start + Duration::from_millis(1200);
        assert!(display.replacement(other.field(), end, |_| true).is_none());
        assert_eq!(
            display.replacement(current.field(), end, |_| true),
            Some(answer)
        );
        event(&mut display, 3, Event::Hide, end).unwrap();
        assert!(
            display
                .replacement(current.field(), end, |_| true)
                .is_none()
        );
    }

    #[test]
    fn invalid_or_expired_show_cancels_the_previous_revision() {
        let mut display = Display::default();
        let start = Instant::now();
        let now = start + Duration::from_millis(10);
        let show = |duration_ms| Event::Show {
            raw: b"TAXI",
            shown_at: start,
            duration_ms,
        };
        for duration in [-1, 0, 1, 10] {
            let old = event(&mut display, 3, show(11), now).unwrap().unwrap();
            assert!(
                event(&mut display, 3, show(duration), now)
                    .unwrap()
                    .is_none()
            );
            assert!(!display.pending(&old, now));
        }
        let previous = event(&mut display, 3, show(11), now).unwrap().unwrap();
        let oversized = Event::Show {
            raw: &[b'x'; 256],
            shown_at: start,
            duration_ms: 11,
        };
        assert!(matches!(
            event(&mut display, 3, oversized, now),
            Err(Error::TooLong)
        ));
        assert!(!display.pending(&previous, now));
    }
}
