//! Capability proof for a texture-managed atlas. A face belongs to the
//! active ImGui context. The caller is bound on a confirmed draw.
use super::*;

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Dynamic {
    pub push: u32,
    pub panel: u32,
    pub io: u32,
    pub font: u32,
    pub add: u32,
    pub remove: u32,
    pub contains: u32,
}

fn field(i: &Ins, offset: u32) -> bool {
    memory(i)
        && i.memory_displacement32() == offset
        && !matches!(i.memory_base(), EBP | ESP | Register::None)
}

fn fields(f: &[Ins], offsets: &[u32]) -> bool {
    offsets
        .iter()
        .all(|&offset| f.iter().any(|i| field(i, offset)))
}

fn context(f: &[Ins]) -> Option<(u32, u32)> {
    unique(f.iter().filter_map(|load| {
        if load.mnemonic() != Mov || !global(load) || load.op1_kind() != OpKind::Memory {
            return None;
        }
        let reg = load.op0_register();
        let receiver = unique(f.iter().filter(|i| {
            i.mnemonic() == Mov
                && i.op0_register() == Register::ECX
                && i.op1_kind() == OpKind::Memory
                && i.memory_base() == reg
                && i.memory_index() == Register::None
        }))?;
        let offset = receiver.memory_displacement32();
        ((8..65536).contains(&offset)
            && offset % 4 == 0
            && f.iter().any(|i| {
                i.mnemonic() == Movss
                    && i.memory_base() == reg
                    && i.memory_displacement32() == offset + 8
            }))
        .then_some((load.memory_displacement32(), offset))
    }))
}

impl Code<'_> {
    fn push_font(&self, frame: &[Ins], slot: u32, offset: u32) -> Option<(u32, u32)> {
        unique(calls(frame).filter_map(|(n, dest)| {
            if n < 2
                || frame[n - 1].mnemonic() != Push
                || !frame[..n].iter().rev().take(5).any(|i| {
                    i.mnemonic() == Movss
                        && i.op0_kind() == OpKind::Memory
                        && i.memory_base() == ESP
                        && i.memory_displacement32() == 0
                })
            {
                return None;
            }
            let f = self.body(dest, 352);
            if !returns(&f, 0)
                || !reads(&f, 4, Mov)
                || !reads(&f, 8, Movss)
                || !fields(&f, &[offset, offset + 8, offset + 12])
                || !f
                    .iter()
                    .any(|i| global(i) && i.memory_displacement32() == slot)
            {
                return None;
            }
            Some((dest, frame[n].next_ip32()))
        }))
    }

    fn io_atlas(&self, slot: u32) -> Option<u32> {
        unique(self.incoming.keys().copied().filter(|&entry| {
            if self.sites(entry).len() < 2 {
                return false;
            }
            let f = self.body(entry, 24);
            let [load, address, end] = f.as_slice() else {
                return false;
            };
            load.mnemonic() == Mov
                && load.op0_register() == EAX
                && global(load)
                && load.memory_displacement32() == slot
                && address.mnemonic() == Add
                && address.op0_register() == EAX
                && immediate(address, 8)
                && end.mnemonic() == Ret
                && end.op_count() == 0
        }))
    }

    fn atlas_ops(&self, io: u32) -> std::collections::BTreeSet<u32> {
        self.sites(io)
            .iter()
            .filter_map(|&site| {
                let f = self.body(site, 32);
                let load = f.get(1)?;
                (call(&f[0]) == Some(io)
                    && load.mnemonic() == Mov
                    && load.op0_register() == Register::ECX
                    && load.memory_base() == EAX
                    && load.memory_index() == Register::None
                    && load.memory_displacement32() == 44)
                    .then(|| f.get(2).and_then(call))
                    .flatten()
            })
            .collect()
    }

    // The memory loader copies a config by value and enters AddFont.
    // Require the exact ABI we read, including the atlas-owned copy
    // branch, merge flag, destination, face sources and texture state.
    fn registration(&self, loader: u32) -> Option<(u32, u32, u32)> {
        let f = self.body(loader, 512);
        if !returns(&f, 20)
            || !reads(&f, 12, Movss)
            || !reads(&f, 16, Mov)
            || !reads(&f, 20, Mov)
            || !config_copy(&f)
        {
            return None;
        }
        let (_, add) = calls(&f).last()?;
        let a = self.body(add, 2048);
        if !returns(&a, 4)
            || !config_copy(&a)
            || !fields(
                &a,
                &[0x28, 0x2c, 0x30, 0x31, 0x38, 0x54, 0x5c, 0x60, 0x68, 0x6c],
            )
            || !a
                .iter()
                .any(|i| i.mnemonic() == Mov && field(i, 0x30) && immediate(i, 1))
        {
            return None;
        }
        let (_, finish) = calls(&a).last()?;
        let finish = self.body(finish, 384);
        if !returns(&finish, 0) || !fields(&finish, &[0x31, 0x42]) {
            return None;
        }
        let (_, clear) = calls(&finish).next()?;
        let (_, glyphs) = calls(&finish).last()?;
        let init = self.body(glyphs, 768);
        if !fields(&init, &[0x24, 0x26]) {
            return None;
        }
        let contains = unique(
            calls(&init)
                .filter_map(|(_, d)| {
                    let q = self.body(d, 448);
                    (returns(&q, 4)
                        && reads(&q, 4, Push)
                        && fields(&q, &[4, 0x18, 0x20, 0x70])
                        && q.iter()
                            .any(|i| i.mnemonic() == Call && i.op0_kind() == OpKind::Register))
                    .then_some(d)
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter(),
        )?;
        Some((add, clear, contains))
    }

    pub(super) fn dynamic(&self, path: TextPath, settings: u32) -> Option<Dynamic> {
        let (slot, offset) = context(&self.body(path.measure, 512))?;
        let push = unique(self.incoming.keys().copied().filter(|&entry| {
            let f = self.body(entry, 352);
            returns(&f, 0)
                && reads(&f, 4, Mov)
                && reads(&f, 8, Movss)
                && fields(&f, &[offset, offset + 8, offset + 12])
                && f.iter()
                    .any(|i| global(i) && i.memory_displacement32() == slot)
                && self.parents(entry, 4096).iter().any(|(_, parent)| {
                    self.push_font(parent, slot, offset)
                        .is_some_and(|(d, _)| d == entry)
                })
        }))?;
        let panel = self
            .push_font(&self.body(settings, 4096), slot, offset)
            .filter(|&(p, _)| p == push)
            .map_or(0, |(_, pc)| pc);
        let io = self.io_atlas(slot)?;
        let ops = self.atlas_ops(io);
        let (add, clear, contains) = unique(ops.iter().filter_map(|&op| self.registration(op)))?;
        let remove = unique(ops.into_iter().filter(|&entry| {
            let f = self.body(entry, 1536);
            returns(&f, 4)
                && reads(&f, 4, Mov)
                && fields(&f, &[0x18, 0x20, 0x54, 0x5c, 0x60, 0x68, 0x6c])
                && calls(&f).next().is_some_and(|(_, target)| target == clear)
        }))?;
        Some(Dynamic {
            push,
            panel,
            io,
            font: offset - 8,
            add,
            remove,
            contains,
        })
    }
}

fn config_copy(f: &[Ins]) -> bool {
    f.iter().enumerate().any(|(n, i)| {
        i.mnemonic() == Movsd
            && i.has_rep_prefix()
            && f[..n].iter().rev().take(6).any(|load| {
                load.mnemonic() == Mov
                    && load.op0_register() == Register::ECX
                    && immediate(load, 30)
            })
    })
}
