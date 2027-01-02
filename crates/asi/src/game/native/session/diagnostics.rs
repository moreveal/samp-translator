use super::*;

#[derive(Default)]
pub(super) struct Diagnostics {
    language_inputs: u16,
    last_size: u32,
    recorded: u32,
    recorded_display: u64,
    textdraw: [u32; 8],
    selection: Option<(bool, u32)>,
    decoding: Option<(Page, &'static str)>,
}

impl Diagnostics {
    pub(super) fn language(&mut self, root: &std::path::Path, sources: u16, result: Option<&str>, confirmed: bool, reset: bool) {
        use std::io::Write;
        if reset { self.language_inputs = 0; }
        if sources & !self.language_inputs == 0 && result.is_none() { return; }
        self.language_inputs |= sources;
        if let Ok(mut log) = std::fs::OpenOptions::new().append(true).create(true).open(root.join("startup.log")) {
            let _ = writeln!(log, "Server language {} ({}). Observed incoming surfaces: {:#x}",
                result.unwrap_or("pending"), if confirmed { "confirmed" } else { "learning" }, self.language_inputs);
        }
    }

    pub(super) fn language_save_failed(&self, root: &std::path::Path) {
        use std::io::Write;
        if let Ok(mut log) = std::fs::OpenOptions::new().append(true).create(true).open(root.join("startup.log")) {
            let _ = writeln!(log, "Server language is session-only. Check profile write access.");
        }
    }

    pub(super) fn encoding(&mut self, root: &std::path::Path, page: Page, state: &'static str) {
        use std::io::Write;
        if self.decoding.replace((page, state)) == Some((page, state)) {
            return;
        }
        if let Ok(mut log) = std::fs::OpenOptions::new().append(true).create(true).open(root.join("startup.log")) {
            let _ = writeln!(log, "Server code page {} ({state})", page.windows_id());
        }
    }

    pub(super) fn selection(&mut self, root: &std::path::Path, state: &compat::Selection) {
        use std::io::Write;
        if self.selection == Some((state.active, state.frame)) {
            return;
        }
        self.selection = Some((state.active, state.frame));
        let label = |bit| {
            if (state.frame >> 16) & bit == 0 { "unavailable" }
            else if state.flags & bit == 0 { "off" }
            else if !state.active { "paused" }
            else { "on" }
        };
        if let Ok(mut log) = std::fs::OpenOptions::new().append(true).open(root.join("startup.log")) {
            let _ = writeln!(log,
                "Translation {}. Chat {}, bubbles {}, labels {}, object text {}. Enabled features: {:#x}",
                if state.active { "enabled" } else { "paused" },
                label(1), label(4), label(8), label(OBJECT_TEXT), state.enabled);
        }
    }

    pub(super) fn record(&mut self, root: &std::path::Path, demo: bool) -> u32 {
        let events = CHAT_EVENTS.load(Ordering::Relaxed);
        let display = DISPLAY_EVENTS.load(Ordering::Relaxed);
        let textdraw = crate::gta::trace::snapshot();
        if !demo && (events != self.recorded || display != self.recorded_display || textdraw != self.textdraw) {
            use std::io::Write;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .append(true)
                .open(root.join("startup.log"))
            {
                use DisplayEvent::*;
                for stage in [MenuShow, MenuHide, MenuLookup, MenuOwnedField, MenuReplacement,
                              HudShow, HudOwnedMessage, HudPrint, HudTranslated, HudFit,
                              HudCenterShow, HudCenterOwned, HudCenterPrint,
                              HudCenterFit, HudCenterRejected,
                              MaterialObserved, MaterialSourceBound, MaterialTranslated, MaterialBound,
                              MaterialDeviceLost, MaterialRejected,
                              WorldLabelDrawn, WorldBubbleDrawn,
                              RoomFontRefreshRequested, RoomFontRangesSubmitted,
                              RoomFontRefreshRejected, RoomDefaultFontSupplement,
                              RoomFontSupplementUnavailable, RoomFontNativeCoverage, RoomFontHookUnavailable,
                              RoomControlObserved, RoomControlDrawn, UiFontUploadFailed,
                              OverlaySkippedOffscreen, OverlayAtEndScene, OverlayDirect,
                              OverlayAtPresent, OverlayPresentUnavailable, RoomCompositeCreated,
                              RoomGlyphMissing, RoomFlowObserved, RoomFlowTranslated,
                              RoomFlowNoHistory, RoomFlowHasHistory, RoomFlowCandidate, RoomFlowComplete,
                              RoomFlowMultipleRuns, RoomFlowWrapped, RoomFlowAmbiguous,
                              RoomFlowUnsupportedMesh, RoomFlowRejectedMesh, RoomFlowRejectedLayout,
                              RoomFlowOverflow, RoomEmitterReady, RoomCountedDraw,
                              RoomDeliveryRequested, RoomDeliveryDrawn, UnicodeTextDraw, UnicodeGameText,
                              UnicodeMenu, UnicodeClient, UnicodeUnavailable] {
                    if (display & !self.recorded_display) & (1 << stage as u32) != 0 {
                        let _ = writeln!(log, "display: {stage:?}");
                    }
                }
                crate::gta::trace::write(&mut log, self.textdraw, textdraw);
                self.textdraw = textdraw;
                self.recorded_display = display;
                for (i, label) in [
                    "font observer attached",
                    "chat font draw",
                    "row translated",
                    "original hovered",
                    "font device lost",
                    "chat refresh after display change",
                    "translated draw after display change",
                    "outgoing translated submit",
                    "outgoing original submit",
                    "client consumed outgoing text",
                    "Enter handled from message queue",
                    "original drawn at EndScene",
                    "language list received wheel input",
                    "language list scrolled",
                    "original drawn alongside settings",
                    "draft drawn alongside settings",
                    "Enter handled on editor thread",
                    "editor Return handler attached",
                    "editor Return handler unavailable",
                    "editor window belongs to a different thread",
                    "editor window subclass unavailable",
                    "native history populated",
                    "native history changed",
                    "native editor active",
                    "history has translated rows",
                    "replacement row matched on chat font",
                    "replacement history active",
                    "room text drawn",
                    "room translation drawn",
                    "room editor active",
                    "room translated submit",
                    "room edit applied",
                ]
                .iter()
                .enumerate()
                {
                    if (events & !self.recorded) & (1 << i) != 0 {
                        let _ = writeln!(log, "chat: {label}");
                    }
                }
            }
            self.recorded = events;
        }
        let size = FRAME_SEEN.load(Ordering::Relaxed);
        if !demo && size != 0 && size != self.last_size {
            use std::io::Write;
            self.last_size = size;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .append(true)
                .open(root.join("startup.log"))
            {
                let _ = writeln!(log, "DX9 back buffer {}x{}", size >> 16, size & 65535);
            }
            let _ = std::fs::write(
                root.join("status.txt"),
                format!(
                    "SA-MP · interface active · Ctrl + Alt + T · {}x{}",
                    size >> 16,
                    size & 65535
                ),
            );
        }
        events
    }
}
