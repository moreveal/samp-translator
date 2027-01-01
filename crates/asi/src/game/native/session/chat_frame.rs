use super::*;

// A delivery follows the retained suffix through slot shifts. Identical
// messages arriving together still have distinct display lifetimes.
#[derive(Default)]
pub(super) struct Deliveries {
    next: u64,
    first: u64,
}

impl Deliveries {
    pub(super) fn advance(&mut self, old: &[client::Row], rows: &[client::Row], continuous: bool) {
        let kept = if continuous { client::retained(old, rows) } else { 0 };
        self.first = self.next.saturating_sub(kept as u64);
        self.next = self.first + rows.len() as u64;
    }

    pub(super) fn id(&self, index: usize) -> u64 {
        self.first + index as u64
    }
}

pub(super) fn publish_chat(
    profile: u32,
    view: ChatViewState,
    demo: bool,
    items: &[Prepared],
) {
    if !demo && items.iter().any(|i| i.original != i.display) {
        chat_event(1 << 24);
    }
    let wire: Vec<_> = items.iter().map(Prepared::message).collect();
    // The C++ consumer copies all strings before returning.
    unsafe {
        st_publish(
            profile,
            view.page as i32,
            view.mode as i32,
            view.status,
            view.flags,
            view.replacement_history,
            wire.as_ptr(),
            wire.len() as u32,
            Page::ALL[view.page].windows_id(),
            view.outgoing_alternative.map_or(-1, |page| page as i32),
        );
    }
}

#[test]
fn repeated_delivery_keeps_the_previous_translation_after_a_slot_shift() {
    use crate::view::decoded;
    let (mut service, requests, _) = crate::service::tests::ready_service(false);
    let row = |slot, stamp| client::Row {
        slot, stamp, body: b"Hello".to_vec(), prefix: vec![], color: 1, prefix_color: 0,
    };
    let doc = samp_text::Document::new(b"Hello", Page::Utf8, &[]).unwrap();
    let mut ids = Deliveries::default();
    let old = [row(99, 1)];
    ids.advance(&[], &old, false);
    service.history.delivery = Some(ids.id(0));
    service.cache.insert("Hello".into(), "First".into());
    let first = decoded(&old[0], &doc, Some(&mut service));
    assert_eq!(first.0[0].1, "First");
    let rows = [row(98, 1), row(99, 2)];
    ids.advance(&old, &rows, true);
    service.fresh = true;
    service.history.delivery = Some(ids.id(1));
    service.cache.insert("Hello".into(), "Second".into());
    let second = decoded(&rows[1], &doc, Some(&mut service));
    assert_eq!(second.0[0].1, "Second");
    service.cache.clear();
    service.fresh = false;
    for (i, expected) in [first, second].into_iter().enumerate() {
        service.history.delivery = Some(ids.id(i));
        assert_eq!(decoded(&rows[i], &doc, Some(&mut service)), expected);
    }
    assert!(requests.try_recv().is_err());
    let prior = ids.id(1);
    ids.advance(&rows, &[row(98, 2), row(99, 3)], true);
    assert_eq!(ids.id(0), prior);
    ids.advance(&rows, &rows, false);
    assert!(ids.id(0) > prior);
}
