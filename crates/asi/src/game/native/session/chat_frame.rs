use super::*;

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
