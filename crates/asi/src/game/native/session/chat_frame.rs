use super::*;

pub(super) fn publish_chat(
    profile: u32,
    flags: u32,
    view: ChatViewState,
    demo: bool,
    rows: &[client::Row],
    items: &[Prepared],
) {
    if !demo && items.iter().any(|i| i.original != i.display) {
        chat_event(1 << 24);
    }
    let wire: Vec<_> = items.iter().map(Prepared::message).collect();
    // Show one real non-ASCII line under each encoding in the menu.
    // Ambiguous bytes never silently change the server encoding.
    let sample = rows.iter().rev().find(|r| !r.body.is_ascii());
    let previews = PAGES.map(|(codec, _)| {
        let s = sample
            .and_then(|r| samp_text::Document::new(&r.body, codec, &[]).ok())
            .map(|doc| {
                doc.spans()
                    .filter_map(|(k, t)| match k {
                        samp_text::Kind::Color(_) => None,
                        samp_text::Kind::Newline
                        | samp_text::Kind::Tab
                        | samp_text::Kind::Control => Some(" "),
                        _ => Some(t),
                    })
                    .collect::<String>()
            })
            .unwrap_or_default();
        CString::new(s).unwrap_or_default()
    });
    let samples = previews.each_ref().map(|s| s.as_ptr());
    // The C++ consumer copies all strings before returning.
    unsafe {
        st_publish(
            profile,
            view.page as i32,
            view.mode as i32,
            view.status,
            flags,
            view.replacement_history,
            wire.as_ptr(),
            wire.len() as u32,
            samples.as_ptr(),
        );
    }
}
