//! First observations only. Never log text, field IDs, pointers or positions.
//! Negative statuses match the renderer's DrawStatus ABI.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const NAMES: [&str; 32] = [
    "allocation failed",
    "submission failed",
    "sprite unavailable",
    "upload failed",
    "raster failed",
    "key sheet device differs",
    "reserved",
    "over capacity",
    "invalid geometry",
    "missing glyph",
    "unsupported control or cluster",
    "too long",
    "no ink",
    "invalid input",
    "Unicode drawn",
    "translated ASCII drawn",
    "original scratch or line mismatch",
    "Unicode draw skipped",
    "font archive pending",
    "native backend unavailable",
    "decoded",
    "no eligible input",
    "original route",
    "translation unavailable",
    "document rejected",
    "unsafe output",
    "Unicode ready",
    "ASCII ready",
    "native continuation",
    "key sheet unavailable",
    "key slot outside atlas",
    "key atlas drawn",
];
static STAGES: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

#[unsafe(no_mangle)]
pub(super) extern "C" fn st_screen_probe(role: u32, rows: u32, status: i32) {
    if role > 3 || rows > 1 || !(-13..=18).contains(&status) {
        return;
    }
    let bit = 1u32 << (status + 13);
    let slot = &STAGES[(role + 4 * rows) as usize];
    if slot.load(Relaxed) & bit == 0 {
        slot.fetch_or(bit, Relaxed);
    }
}

pub(crate) fn snapshot() -> [u32; 8] {
    std::array::from_fn(|i| STAGES[i].load(Relaxed))
}

pub(crate) fn write(log: &mut impl std::io::Write, before: [u32; 8], now: [u32; 8]) {
    for (i, &stages) in now.iter().enumerate() {
        let new = stages & !before[i];
        for (j, stage) in NAMES.iter().enumerate() {
            if new & (1 << j) != 0 {
                let flow = if i < 4 { "single" } else { "multiline" };
                let _ = writeln!(log, "TextDraw font {} {flow}: {stage}", i % 4);
            }
        }
    }
}
