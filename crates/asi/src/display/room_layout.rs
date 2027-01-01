//! Text metrics, drawing and optional capabilities of a room owner.
//! Only index direct calls here. A candidate must decode from an entry,
//! satisfy its argument contract and converge with the other callers.
//! The compiler can inline the label splitter, clipping or atlas reset.
use iced_x86::{
    Decoder, DecoderOptions, Instruction as Ins,
    Mnemonic::*,
    OpKind,
    Register::{self, EAX, EBP, ESP},
};
use std::collections::BTreeMap;

#[path = "room_dynamic.rs"]
mod dynamic;
#[path = "room_flow.rs"]
mod flow;

struct Code<'a> {
    bytes: &'a [u8],
    base: u32,
    incoming: BTreeMap<u32, Vec<u32>>,
}

fn call(i: &Ins) -> Option<u32> {
    (i.mnemonic() == Call && i.op0_kind() == OpKind::NearBranch32).then(|| i.near_branch32())
}

fn calls(f: &[Ins]) -> impl Iterator<Item = (usize, u32)> + '_ {
    f.iter()
        .enumerate()
        .filter_map(|(n, i)| Some((n, call(i)?)))
}

fn unique<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let v = values.next()?;
    values.next().is_none().then_some(v)
}

fn memory(i: &Ins) -> bool {
    i.op0_kind() == OpKind::Memory || i.op1_kind() == OpKind::Memory
}

fn global(i: &Ins) -> bool {
    memory(i) && i.memory_base() == Register::None && i.memory_index() == Register::None
}

fn immediate(i: &Ins, value: u32) -> bool {
    match i.op1_kind() {
        OpKind::Immediate8 => i.immediate8() as u32 == value,
        OpKind::Immediate8to32 => i.immediate8to32() as u32 == value,
        OpKind::Immediate32 => i.immediate32() == value,
        _ => false,
    }
}

fn returns(f: &[Ins], pop: u16) -> bool {
    f.last().is_some_and(|i| {
        i.mnemonic() == Ret
            && if pop == 0 {
                i.op_count() == 0
            } else {
                i.op_count() == 1 && i.immediate16() == pop
            }
    })
}

// Normalize frame-pointer and stack-pointer addressing for the arguments
// read before a callee can change ESP. Offsets exclude the return address.
fn argument(f: &[Ins], index: usize) -> Option<u32> {
    let i = &f[index];
    if !memory(i) || i.memory_index() != Register::None {
        return Option::None;
    }
    let disp = i.memory_displacement32();
    if i.memory_base() == EBP
        && f[..index]
            .iter()
            .any(|j| j.mnemonic() == Mov && j.op0_register() == EBP && j.op1_register() == ESP)
    {
        return disp.checked_sub(4);
    }
    // An aligned stack may retain the argument pointer in a different
    // saved register across the function's local frame.
    if let [save, frame, ..] = &f[..index]
        && save.mnemonic() == Push && save.op0_kind() == OpKind::Register
        && frame.mnemonic() == Mov && frame.op0_register() == save.op0_register()
        && frame.op1_register() == ESP && i.memory_base() == frame.op0_register()
        && f[2..index].iter().take(6).any(|j| j.mnemonic() == And && j.op0_register() == ESP)
    {
        return disp.checked_sub(4);
    }
    if i.memory_base() != ESP {
        return Option::None;
    }
    let depth = f[..index]
        .iter()
        .map(|j| match j.mnemonic() {
            Push => 4,
            Pop => -4,
            Sub if j.op0_register() == ESP
                && matches!(j.op1_kind(), OpKind::Immediate8to32 | OpKind::Immediate32) =>
            {
                j.immediate(1) as i32
            }
            Add if j.op0_register() == ESP
                && matches!(j.op1_kind(), OpKind::Immediate8to32 | OpKind::Immediate32) =>
            {
                (j.immediate(1) as i32).wrapping_neg()
            }
            _ => 0,
        })
        .fold(0i32, i32::wrapping_add);
    disp.checked_sub(depth as u32)
}

fn reads(f: &[Ins], offset: u32, op: iced_x86::Mnemonic) -> bool {
    f.iter()
        .enumerate()
        .any(|(n, i)| i.mnemonic() == op && argument(f, n) == Some(offset))
}

impl<'a> Code<'a> {
    fn new(bytes: &'a [u8], base: u32) -> Self {
        let mut incoming = BTreeMap::<_, Vec<_>>::new();
        for i in Decoder::with_ip(32, bytes, base.into(), DecoderOptions::NONE) {
            if let Some(dest) = call(&i) {
                if (dest.wrapping_sub(base) as usize) < bytes.len() {
                    incoming.entry(dest).or_default().push(i.ip32());
                }
            }
        }
        Self {
            bytes,
            base,
            incoming,
        }
    }

    fn sites(&self, dest: u32) -> &[u32] {
        self.incoming
            .get(&dest)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn body(&self, entry: u32, limit: usize) -> Vec<Ins> {
        let Some(bytes) = self.bytes.get(entry.wrapping_sub(self.base) as usize..) else {
            return vec![];
        };
        let mut result = Vec::new();
        let mut end = entry;
        for i in Decoder::with_ip(
            32,
            &bytes[..limit.min(bytes.len())],
            entry.into(),
            DecoderOptions::NONE,
        ) {
            if i.is_invalid() || i.mnemonic() == Int3 {
                break;
            }
            if i.mnemonic() == Nop {
                continue;
            }
            if i.is_jcc_short_or_near() || i.is_jmp_short_or_near() {
                end = end.max(i.near_branch32());
            }
            result.push(i);
            if i.mnemonic() == Ret && i.ip32() >= end {
                break;
            }
        }
        result
    }

    // Decode from a known caller entry, including early-return branches.
    fn parents(&self, dest: u32, limit: usize) -> Vec<(u32, Vec<Ins>)> {
        let mut result = BTreeMap::new();
        for &site in self.sites(dest) {
            for (&entry, _) in self
                .incoming
                .range(site.saturating_sub(limit as u32)..site)
                .rev()
                .take(6)
            {
                if result.contains_key(&entry) {
                    break;
                }
                let f = self.body(entry, limit);
                if f.iter().any(|i| i.ip32() == site && call(i) == Some(dest)) {
                    result.insert(entry, f);
                    break;
                }
            }
        }
        result.into_iter().collect()
    }
}

// FindRenderedTextEnd stops at two consecutive hash characters, advancing
// by one byte around a loop. Some builds inline it at every use.
fn splitter(f: &[Ins]) -> bool {
    f.iter().enumerate().any(|(n, i)| {
        if i.mnemonic() != Cmp || !immediate(i, b'#'.into()) {
            return false;
        }
        let tail = &f[n + 1..];
        tail.iter().take(6).any(|j| {
            j.mnemonic() == Cmp
                && j.op0_kind() == OpKind::Memory
                && j.memory_displacement32() == 1
                && (j.op1_register() == i.op0_register() || immediate(j, b'#'.into()))
        }) && tail
            .iter()
            .take(12)
            .any(|j| j.is_jcc_short_or_near() && j.near_branch32() < i.ip32())
    })
}

fn unbounded(f: &[Ins]) -> bool {
    f.iter()
        .any(|i| i.mnemonic() == Mov && immediate(i, f32::MAX.to_bits()))
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct TextPath {
    measure: u32,
    add: u32,
    metrics: u32,
    render: u32,
    extended: bool,
}

fn utf8_decoder(f: &[Ins]) -> bool {
    [6, 12, 18].iter().all(|&bits| {
        f.iter().any(|i| i.mnemonic() == Shl && immediate(i, bits))
    }) && f.iter().filter(|i| i.mnemonic() == And && immediate(i, 63)).count() >= 2
}

impl Code<'_> {
    fn visible(&self, f: &[Ins]) -> bool {
        splitter(f)
            || calls(f)
                .take(3)
                .any(|(_, dest)| splitter(&self.body(dest, 128)))
    }

    // CalcTextSize and AddText must use the same UTF-8 implementation.
    // A draw list alone cannot distinguish a line from its outline,
    // a widget caption or an input field.
    fn text_path(&self) -> Option<TextPath> {
        let mut measures = vec![];
        let mut draws = vec![];
        for (&entry, sites) in &self.incoming {
            if sites.len() < 2 {
                continue;
            }
            let f = self.body(entry, 512);
            if returns(&f, 0)
                && unbounded(&f)
                && reads(&f, 16, Cmp)
                && reads(&f, 20, Movss)
                && reads(&f, 4, Mov)
                && self.visible(&f)
            {
                for (n, core) in calls(&f) {
                    if unbounded(&f[..n]) && f[n..].iter().any(|i| i.mnemonic() == Cvttss2si) {
                        measures.push((entry, core));
                    }
                }
            }
            if (returns(&f, 40) || returns(&f, 32))
                && (reads(&f, 24, Mov) || reads(&f, 24, Cmp))
                && reads(&f, 8, Movss)
                && f.iter().enumerate().any(|(n, i)| {
                    i.mnemonic() == Test && immediate(i, 0xff000000) && argument(&f, n) == Some(16)
                })
            {
                draws.push((entry, returns(&f, 40), f));
            }
        }
        let mut paths = Vec::new();
        for (measure, metrics) in measures {
            let m = self.body(metrics, 4096);
            if !(returns(&m, 28) || returns(&m, 32)) {
                continue;
            }
            let Some(decode) = unique(calls(&m).map(|(_, d)| d).filter(|&d| {
                utf8_decoder(&self.body(d, 640))
            })) else {
                continue;
            };
            for &(add, extended, ref f) in &draws {
                for (_, render) in calls(f) {
                    let r = self.body(render, 6144);
                    if (returns(&r, 36) || returns(&r, 48))
                        && calls(&r).any(|(_, d)| d == decode)
                    {
                        paths.push(TextPath { measure, add, metrics, render, extended });
                    }
                }
            }
        }
        unique(paths.into_iter())
    }

    #[cfg(test)]
    fn controls(&self) -> Option<[u32; 14]> {
        self.labels(self.text_path()?)
    }

    fn labels(&self, path: TextPath) -> Option<[u32; 14]> {
        let TextPath { measure, add, .. } = path;
        let mut direct = vec![];
        let mut clipped = vec![];
        for (entry, f) in self.parents(add, 1024) {
            if !returns(&f, 0) {
                continue;
            }
            let Some((at, _)) = unique(calls(&f).filter(|&(_, d)| d == add)) else {
                continue;
            };
            let before = &f[..at];
            let after = f[at].next_ip32();
            if reads(before, 20, Cmp) && self.visible(before) {
                direct.push((entry, after));
            } else if calls(before).any(|(_, d)| d == measure) {
                for (parent, p) in self.parents(entry, 256) {
                    if returns(&p, 0) && self.visible(&p) {
                        clipped.push((parent, after))
                    }
                }
            } else if unbounded(before) && self.visible(before) {
                clipped.push((entry, after));
            }
        }
        let (plain_entry, plain) = unique(direct.into_iter())?;
        let (clip_entry, clip) = unique(clipped.into_iter())?;
        let (field_size, wrapped) = self.fields(measure, plain_entry, add).unwrap_or_default();
        // These optional callers use the extended draw ABI. Never install
        // them on a plain ImDrawList that lacks the trailing arguments.
        let ((combo, preview), (size, draw, short), (font, tab_size, tab_draw)) =
            if path.extended {
                (
                    self.combo(measure, plain_entry, clip_entry).unwrap_or_default(),
                    self.panel(measure, add).unwrap_or_default(),
                    self.tabs(measure, add).unwrap_or_default(),
                )
            } else {
                Default::default()
            };
        Some([
            measure, add, plain, clip, combo, preview, size, draw, short, field_size, wrapped,
            font, tab_size, tab_draw,
        ])
    }

    // A room tab bypasses widget measurement. Its title and optional
    // unread badge each measure through the same font and draw a rectangle
    // and text. Both badge branches test the same member of the room.
    fn tabs(&self, measure: u32, add: u32) -> Option<(u32, u32, u32)> {
        let widget = self.body(measure, 512);
        let mut matches = Vec::new();
        for (entry, f) in self.parents(add, 1536) {
            if self.sites(entry).len() < 2 || !returns(&f, 0) {
                continue;
            }
            let edges: Vec<_> = calls(&f).collect();
            let draws: Vec<_> = edges.windows(2).filter(|w| w[1].1 == add).collect();
            let [title, badge] = draws[..] else { continue };
            let (background, rect) = title[0];
            let paint = title[1].0;
            let (fill, second) = badge[0];
            let counter = badge[1].0;
            if rect != second || rect == add {
                continue;
            }
            let r = self.body(rect, 384);
            if !returns(&r, 20)
                || !r
                    .iter()
                    .any(|i| i.mnemonic() == Test && immediate(i, 0xff000000))
            {
                continue;
            }
            let guard = |start: usize, skip: usize, limit: u32| {
                let tail = f.get(start + 1..)?.iter().take(6);
                let mut member = None;
                for i in tail {
                    if i.mnemonic() == Je
                        && i.near_branch32() > f[skip].ip32()
                        && i.near_branch32() <= limit
                    {
                        return member;
                    }
                    if matches!(i.mnemonic(), Mov | Cmp)
                        && memory(i)
                        && !global(i)
                        && !matches!(i.memory_base(), ESP | EBP)
                        && i.memory_size().size() == 4
                    {
                        member = Some((i.memory_base(), i.memory_displacement32()));
                    }
                }
                None
            };
            let Some(unread) = guard(paint, counter, f.last()?.ip32()) else {
                continue;
            };
            for (at, font) in calls(&f[..background]) {
                let Some((count, _)) =
                    unique(calls(&f[..background]).filter(|&(n, d)| n > at && d == font))
                else {
                    continue;
                };
                if guard(at, count, f[background].ip32()) != Some(unread) || fill <= paint {
                    continue;
                }
                let m = self.body(font, 256);
                // thiscall(out, begin, end, flags, wrap) forwards to the
                // same full text metrics operation as CalcTextSize.
                if returns(&m, 20)
                    && unbounded(&m)
                    && reads(&m, 20, Movss)
                    && [4, 8, 12, 16].iter().all(|&arg| reads(&m, arg, Push))
                    && calls(&m).any(|(_, core)| calls(&widget).any(|(_, d)| d == core))
                {
                    matches.push((font, f[at].next_ip32(), f[paint].next_ip32()));
                }
            }
        }
        unique(matches.into_iter())
    }

    // Numeric controls split the caption from the editor, then call TextEx
    // with an explicit end. Its long path uses the plain renderer for
    // individual lines. The short path measures once and forwards wrap.
    fn fields(&self, measure: u32, plain: u32, add: u32) -> Option<(u32, u32)> {
        let mut fields = vec![];
        for (_, f) in self.parents(plain, 2048) {
            if calls(&f).filter(|&(_, d)| d == measure).count() < 2 {
                continue;
            }
            let Some((at, _)) = calls(&f).filter(|&(_, d)| d == measure).last() else {
                continue;
            };
            let Some((_, wrap)) = calls(&f[at + 1..]).last() else {
                continue;
            };
            let w = self.body(wrap, 320);
            if !returns(&w, 0) || !reads(&w, 20, Movss) {
                continue;
            }
            if let Some((n, _)) = unique(calls(&w).filter(|&(_, d)| d == add)) {
                fields.push((f[at].next_ip32(), w[n].next_ip32()));
            }
        }
        unique(fields.into_iter())
    }

    // The preview and selectable list both call the getter supplied in
    // argument three. Only the preview may receive a different pointer.
    fn combo(&self, measure: u32, plain: u32, clip: u32) -> Option<(u32, u32)> {
        let widgets = self.parents(clip, 3072);
        let mut matches = vec![];
        for (begin, f) in &widgets {
            if !calls(f).any(|(_, d)| d == plain) || !calls(f).any(|(_, d)| d == measure) {
                continue;
            }
            for (entry, p) in self.parents(*begin, 1024) {
                if !returns(&p, 0) {
                    continue;
                }
                let getters: Vec<_> = p
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.mnemonic() == Call && i.op0_kind() == OpKind::Memory)
                    .collect();
                let [(first, a), (second, b)] = getters[..] else {
                    continue;
                };
                if argument(&p, first) != Some(12)
                    || argument(&p, second) != Some(12)
                    || a.memory_base() != b.memory_base()
                    || !calls(&p[first..second]).any(|(_, d)| d == *begin)
                    || !calls(&p[second..]).any(|(_, d)| {
                        widgets.iter().any(|(w, h)| {
                            *w == d && d != *begin && calls(h).any(|(_, v)| v == measure)
                        })
                    })
                {
                    continue;
                }
                if p[first + 1..second]
                    .iter()
                    .take(4)
                    .any(|i| i.mnemonic() == Add && i.op0_register() == ESP && immediate(i, 12))
                {
                    matches.push((entry, a.next_ip32()))
                }
            }
        }
        unique(matches.into_iter())
    }

    // A status row measures an owned string, draws the same rectangle
    // twice (background + bounded progress), then draws the string and
    // advances to the next node. Other uses of the short overload are out.
    fn panel(&self, measure: u32, add: u32) -> Option<(u32, u32, u32)> {
        let full = self.body(add, 512);
        let mut panels = vec![];
        for &site in self.sites(measure) {
            let f = self.body(site, 768);
            let mut edges = calls(&f);
            let (Some((_, m)), Some((a, background)), Some((b, fill)), Some((c, short))) =
                (edges.next(), edges.next(), edges.next(), edges.next())
            else {
                continue;
            };
            if m != measure
                || background != fill
                || !f[a..b].iter().any(|i| i.mnemonic() == Minss)
                || !f[a..b].iter().any(|i| i.mnemonic() == Mulss)
                || !f[b..c].iter().any(|i| {
                    i.mnemonic() == Cmp && immediate(i, 15) && i.memory_displacement32() == 20
                })
                || !f[c..]
                    .iter()
                    .take(28)
                    .any(|i| i.is_jcc_short_or_near() && i.near_branch32() < site)
            {
                continue;
            }
            let s = self.body(short, 256);
            if !returns(&s, 24) || !reads(&s, 16, Mov) && !reads(&s, 16, Push) {
                continue;
            }
            // Either delegate to AddText or inline it and share its final font renderer.
            if calls(&s).any(|(_, d)| d == add)
                || (s
                    .iter()
                    .any(|i| i.mnemonic() == Test && immediate(i, 0xff000000))
                    && calls(&s).any(|(_, d)| calls(&full).any(|(_, target)| target == d)))
            {
                panels.push((f[0].next_ip32(), f[c].next_ip32(), short))
            }
        }
        unique(panels.into_iter())
    }
}

// CalcTextSize reads the current font and its pixel size from adjacent
// context fields, then passes that font as the receiver of the metrics call.
fn current_font(f: &[Ins]) -> Option<(u32, u32)> {
    unique(f.iter().enumerate().filter_map(|(n, load)| {
        if load.mnemonic() != Mov || !global(load) || load.op1_kind() != OpKind::Memory {
            return None;
        }
        let reg = load.op0_register();
        let rest = &f[n + 1..];
        let end = rest.iter().position(|op| {
            op.mnemonic() == Mov && op.op0_register() == reg && global(op)
        }).unwrap_or(rest.len());
        let rest = &rest[..end];
        let offset = unique(rest.iter().enumerate().filter_map(|(i, op)| {
            let field = op.memory_displacement32();
            (op.mnemonic() == Mov && op.op0_register() == Register::ECX
                && op.op1_kind() == OpKind::Memory && op.memory_base() == reg
                && op.memory_index() == Register::None && (4..65536).contains(&field)
                && field % 4 == 0
                && rest[..i].iter().any(|v| v.mnemonic() == Movss
                    && v.op1_kind() == OpKind::Memory && v.memory_base() == reg
                    && v.memory_displacement32() == field + 4)
                && calls(&rest[i..]).next().is_some()).then_some(field)
        }))?;
        Some((load.memory_displacement32(), offset))
    }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn room_find_controls(start: *const u8, len: usize, out: *mut [u32; 17]) -> bool {
    let code = Code::new(
        unsafe { std::slice::from_raw_parts(start, len) },
        start as u32,
    );
    let Some(path) = code.text_path() else {
        return false;
    };
    let Some(sites) = code.labels(path) else {
        return false;
    };
    let (slot, offset) = if path.extended {
        current_font(&code.body(sites[0], 512)).unwrap_or_default()
    } else {
        (0, 0)
    };
    unsafe {
        (&mut *out)[..14].copy_from_slice(&sites);
        (*out)[14] = slot;
        (*out)[15] = offset;
        (*out)[16] = path.extended as u32;
    }
    true
}

// Atlas discovery starts at a deferred flag, not at a particular frame
// routine. Verify both sides of the flag before returning a writable site.
impl Code<'_> {
    fn fonts(&self) -> Option<[u32; 9]> {
        let checks = Decoder::with_ip(32, self.bytes, self.base.into(), DecoderOptions::NONE)
            .into_iter()
            .filter(|i| i.mnemonic() == Cmp && global(i) && i.memory_size().size() == 1);
        unique(checks.filter_map(|test| self.refresh(test)))
    }

    fn refresh(&self, test: Ins) -> Option<[u32; 9]> {
        let f = self.body(test.ip32(), 768);
        let branch = f.get(1)?;
        if branch.mnemonic() != Je {
            return None;
        }
        let exit = f.iter().position(|i| i.ip32() == branch.near_branch32())?;
        if exit < 5 || calls(f.get(exit..)?).take(3).count() < 3 {
            return None;
        }
        let flag = test.memory_displacement32();
        let clear = &f[exit - 1];
        if clear.mnemonic() != Mov
            || !global(clear)
            || clear.op0_kind() != OpKind::Memory
            || clear.memory_displacement32() != flag
            || clear.memory_size().size() != 1
            || !(immediate(&test, 0) && immediate(clear, 0)
                || test.op1_kind() == OpKind::Register
                    && test.op1_register() == clear.op1_register())
        {
            return None;
        }
        let conditional = &f[2..exit - 1];
        let (last, invalidate) = calls(conditional).last()?;
        if !self.invalidates(invalidate) {
            return None;
        }
        let change = &conditional[..last];
        if let Some((_, reset)) = unique(calls(change)) {
            self.rebuild(&self.body(reset, 1024), flag)
        } else {
            self.rebuild(change, flag)
        }
    }

    fn invalidates(&self, entry: u32) -> bool {
        let mut f = self.body(entry, 256);
        if let Some(i) = f.first().filter(|i| i.is_jmp_short_or_near()) {
            f = self.body(i.near_branch32(), 256);
        }
        // DX9 releases several resources through IUnknown::Release and
        // clears the corresponding slots, including the atlas texture.
        returns(&f, 0)
            && f.windows(2)
                .filter(|w| {
                    w[0].mnemonic() == Call
                        && w[0].op0_kind() == OpKind::Memory
                        && w[0].memory_displacement32() == 8
                        && w[1].mnemonic() == Mov
                        && w[1].op0_kind() == OpKind::Memory
                })
                .count()
                >= 3
    }

    fn rebuild(&self, f: &[Ins], flag: u32) -> Option<[u32; 9]> {
        // The selected file and default fallback share a builder. Each
        // builder registers multiple sizes of a face/outline pair.
        let mut layouts = vec![];
        for (first, build) in calls(f) {
            if calls(&f[..first]).any(|(_, d)| d == build)
                || !calls(&f[first + 1..]).any(|(_, d)| d == build)
            {
                continue;
            }
            let b = self.body(build, 3072);
            for (at, pair) in calls(&b) {
                if calls(&b[..at]).any(|(_, d)| d == pair)
                    || !calls(&b[at + 1..]).any(|(_, d)| d == pair)
                {
                    continue;
                }
                let p = self.body(pair, 1536);
                if !returns(&p, 28) {
                    continue;
                }
                if let Some((getter, table, sites)) = self.registrations(&p) {
                    let selection = self.selection(&f[..first], &p, sites).unwrap_or_default();
                    layouts.push([
                        getter, table, flag, selection, sites[0], sites[1], sites[2], sites[3],
                        pair,
                    ]);
                }
            }
        }
        unique(layouts.into_iter())
    }

    fn registrations(&self, p: &[Ins]) -> Option<(u32, u32, [u32; 4])> {
        let mut cases = Vec::new();
        for (n, getter) in calls(p) {
            let g = self.body(getter, 32);
            let [value, ret] = g.as_slice() else { continue };
            if value.mnemonic() != Mov
                || value.op0_register() != EAX
                || value.op1_kind() != OpKind::Immediate32
                || ret.mnemonic() != Ret
                || ret.op_count() != 0
            {
                continue;
            }
            let tail = &p[n + 1..];
            let (next, add) = calls(tail).next()?;
            let pushes: Vec<_> = tail[..next]
                .iter()
                .filter(|i| i.mnemonic() == Push)
                .collect();
            if pushes.len() != 5
                || pushes[0].op0_register() != EAX
                || pushes[3].op0_kind() != OpKind::Memory
                || pushes[4].op0_kind() != OpKind::Memory
                || pushes[3].memory_base() != pushes[4].memory_base()
                || pushes[3].memory_displacement32() != 4
                || pushes[4].memory_displacement32() != 0
            {
                continue;
            }
            cases.push((getter, value.immediate32(), add, p[n].next_ip32()));
        }
        let [
            (getter, table, add, a),
            (_, _, _, b),
            (_, _, _, c),
            (_, _, _, d),
        ] = cases[..]
        else {
            return None;
        };
        if !cases.iter().all(|&(g, _, t, _)| g == getter && t == add) {
            return None;
        }
        let register = self.body(add, 512);
        if !returns(&register, 20)
            || !register
                .iter()
                .any(|i| i.mnemonic() == Movsd && i.has_rep_prefix())
            || !register.iter().enumerate().any(|(n, i)| {
                i.mnemonic() == Mov
                    && argument(&register, n) == Some(20)
                    && register[n + 1..]
                        .iter()
                        .any(|j| j.mnemonic() == Cmovne && j.op1_register() == i.op0_register())
            })
        {
            return None;
        }
        Some((getter, table, [a, b, c, d]))
    }

    // Only borrow a font if both registrations use argument five, copy
    // the non-owning config and the host frees exclusively owned blobs.
    fn selection(&self, before: &[Ins], p: &[Ins], sites: [u32; 4]) -> Option<u32> {
        let (_, load) = p
            .iter()
            .enumerate()
            .find(|(n, i)| i.mnemonic() == Mov && argument(p, *n) == Some(20))?;
        let blob = load.op0_register();
        // The extension-only range is safe exclusively for the merge
        // slot of each pair. Require the data and size from argument five.
        for (index, site) in sites.into_iter().enumerate() {
            let start = p.iter().position(|i| i.next_ip32() == site)? + 1;
            let source = p[start..]
                .iter()
                .take_while(|i| i.mnemonic() != Call)
                .filter(|i| i.mnemonic() == Push)
                .last()?;
            if (source.memory_base() == blob) != (index % 2 == 1) {
                return None;
            }
        }
        let copy = p
            .iter()
            .position(|i| i.mnemonic() == Movsd && i.has_rep_prefix())?;
        let field = |reg| {
            p[..copy]
                .iter()
                .rev()
                .find(|i| i.mnemonic() == Lea && i.op0_register() == reg)
        };
        let src = field(Register::ESI)?;
        let dst = field(Register::EDI)?;
        if !p[..copy].iter().any(|i| {
            i.mnemonic() == Mov
                && immediate(i, 2)
                && i.memory_base() == src.memory_base()
                && i.memory_displacement32() == src.memory_displacement32().wrapping_add(8)
        }) || !p[copy + 1..].iter().take(6).any(|i| {
            i.mnemonic() == Mov
                && i.memory_base() == dst.memory_base()
                && i.memory_displacement32() == dst.memory_displacement32().wrapping_add(60)
                && i.memory_size().size() == 1
        }) {
            return None;
        }
        let (at, reset) = calls(before).last()?;
        let clear = self.body(reset, 512);
        if !owned_only(&clear)
            && !calls(&clear)
                .take(1)
                .any(|(_, d)| owned_only(&self.body(d, 512)))
        {
            return None;
        }
        let rest = &before[at + 1..];
        unique(rest.windows(3).filter_map(|w| {
            let [load, test, jump] = w else { return None };
            if load.mnemonic() != Mov
                || !global(load)
                || load.op1_kind() != OpKind::Memory
                || test.mnemonic() != Test
                || test.op0_register() != load.op0_register()
                || test.op1_register() != load.op0_register()
                || jump.mnemonic() != Jne
            {
                return None;
            }
            let custom = rest.iter().position(|i| i.ip32() == jump.near_branch32())?;
            let index = load.op0_register();
            let scale = &rest[custom];
            let indexed = (scale.mnemonic() == Imul && scale.op1_register() == index)
                || (scale.mnemonic() == Lea
                    && scale.memory_base() == index
                    && scale.memory_index() == index);
            indexed.then(|| load.memory_displacement32())
        }))
    }
}

fn owned_only(f: &[Ins]) -> bool {
    f.windows(2).any(|w| {
        w[0].mnemonic() == Cmp
            && immediate(&w[0], 1)
            && w[0].memory_displacement32() == 8
            && w[0].memory_size().size() == 1
            && w[1].mnemonic() == Jne
            && f.iter().any(|i| {
                call(i).is_some() && i.ip32() > w[1].ip32() && i.ip32() < w[1].near_branch32()
            })
    }) && f.iter().any(|i| i.mnemonic() == Add && immediate(i, 120))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn room_find_fonts(start: *const u8, len: usize, out: *mut [u32; 9]) -> bool {
    let code = Code::new(
        unsafe { std::slice::from_raw_parts(start, len) },
        start as u32,
    );
    let Some(sites) = code.fonts() else {
        return false;
    };
    unsafe { *out = sites };
    true
}

/// Exercise the same decoded graph at a new address and with two equally
/// valid implementations. Only relative code edges move in these copies.
#[cfg(test)]
pub(crate) fn check_variants(image: &[u8], measure: u32) {
    let word = |i| u32::from_le_bytes(image[i..i + 4].try_into().unwrap()) as usize;
    let pe = word(60);
    let headers = pe + 24 + (word(pe + 20) & 65535);
    let (base, code) = (0..word(pe + 4) >> 16)
        .find_map(|i| {
            let header = headers + i * 40;
            let start = word(header + 12);
            let end = start + word(header + 8);
            (start..end)
                .contains(&(measure as usize))
                .then(|| (start as u32, &image[start..end]))
        })
        .unwrap();
    let original = Code::new(code, base);
    let mut padded = vec![0x90; 37];
    padded.extend_from_slice(code);
    let delta = 0x5000_0000;
    let moved = Code::new(&padded, base + delta);
    let shift = delta + 37;
    assert_eq!(
        moved.controls().unwrap(),
        original.controls().unwrap().map(|site| site + shift)
    );
    let metrics = original.body(original.controls().unwrap()[0], 512);
    let context = current_font(&metrics).unwrap();
    assert_eq!(current_font(&moved.body(moved.controls().unwrap()[0], 512)), Some(context));
    assert!(current_font(&[metrics.clone(), metrics].concat()).is_none());
    let mut fonts = original.fonts().unwrap();
    // The table, refresh flag and selection are absolute data operands.
    for index in [0, 4, 5, 6, 7, 8] {
        fonts[index] += shift;
    }
    assert_eq!(moved.fonts().unwrap(), fonts);
    padded.extend([0xcc; 32]);
    padded.extend_from_slice(code);
    let duplicate = Code::new(&padded, base + delta);
    assert!(duplicate.controls().is_none());
    assert!(duplicate.fonts().is_none());
}
