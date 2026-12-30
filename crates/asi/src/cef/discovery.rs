use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};
use std::collections::BTreeSet;

pub struct Image<'a> {
    pub base: u32,
    pub data: &'a [u8],
    pub executable: Vec<(usize, usize)>,
    pub writable: Vec<(usize, usize)>,
}
#[derive(Clone, Debug)]
pub struct Candidate {
    pub sender: u32,
    pub context_slot: u32,
    pub initialized: u32,
}
impl Image<'_> {
    fn offset(&self, address: u32) -> Option<usize> {
        address
            .checked_sub(self.base)
            .map(|v| v as usize)
            .filter(|v| *v < self.data.len())
    }
    fn writable(&self, address: u32) -> bool {
        self.offset(address)
            .is_some_and(|p| self.writable.iter().any(|(a, b)| *a <= p && p + 4 <= *b))
    }
    fn instructions(&self, address: u32, limit: usize) -> Vec<Instruction> {
        let Some(p) = self.offset(address) else {
            return Vec::new();
        };
        let end = (p + limit).min(self.data.len());
        let mut decoder =
            Decoder::with_ip(32, &self.data[p..end], address as u64, DecoderOptions::NONE);
        let mut result = Vec::new();
        while decoder.can_decode() {
            let ins = decoder.decode();
            if ins.is_invalid() {
                break;
            }
            result.push(ins);
            if ins.mnemonic() == Mnemonic::Ret {
                break;
            }
        }
        result
    }
    fn context(&self, address: u32) -> Option<(u32, u32)> {
        let code = self.instructions(address, 256);
        let slots: Vec<_> = code
            .iter()
            .filter(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && i.op0_kind() == OpKind::Register
                    && i.op0_register() == Register::EAX
                    && i.op1_kind() == OpKind::Immediate32
                    && self.writable(i.immediate32())
            })
            .map(|i| i.immediate32())
            .collect();
        let guard = code
            .iter()
            .find(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && i.op0_kind() == OpKind::Register
                    && i.op0_register() == Register::AL
                    && i.op1_kind() == OpKind::Memory
                    && i.memory_base() == Register::None
                    && self.writable(i.memory_displacement32())
            })?
            .memory_displacement32();
        // Inspect both return paths of the guarded static accessor.
        let tail = code.last()?.next_ip32();
        let other = self.instructions(tail, 24);
        let tail_slot = other
            .iter()
            .find(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && i.op0_register() == Register::EAX
                    && i.op1_kind() == OpKind::Immediate32
            })?
            .immediate32();
        let slot = *slots.first()?;
        (slots.iter().all(|v| *v == slot)
            && tail_slot == slot
            && code.iter().any(|i| i.mnemonic() == Mnemonic::Call))
        .then_some((slot, guard))
    }
    pub fn discover(&self) -> Vec<Candidate> {
        let text = b"ExecuteJs\0";
        let names: Vec<_> = self
            .data
            .windows(text.len())
            .enumerate()
            .filter(|(_, b)| *b == text)
            .map(|(p, _)| self.base + p as u32)
            .collect();
        if names.is_empty() {
            return Vec::new();
        }
        let mut command_ids = BTreeSet::new();
        for p in (0..self.data.len().saturating_sub(4)).step_by(4) {
            let ptr = u32::from_le_bytes(self.data[p..p + 4].try_into().unwrap());
            if !names.contains(&ptr) {
                continue;
            }
            // Find the diagnostic command table by its initial "Invalid" entry.
            for index in 1..128usize {
                let Some(start) = p.checked_sub(index * 4) else {
                    break;
                };
                let first = u32::from_le_bytes(self.data[start..start + 4].try_into().unwrap());
                if self
                    .offset(first)
                    .is_some_and(|v| self.data.get(v..v + 8) == Some(b"Invalid\0"))
                {
                    command_ids.insert(index as u16);
                }
            }
        }
        if command_ids.is_empty() {
            return Vec::new();
        }
        let mut functions = Vec::new();
        for &(start, end) in &self.executable {
            for p in start..end.saturating_sub(3) {
                if self.data[p..p + 3] == [0x55, 0x89, 0xe5]
                    || self.data[p..p + 3] == [0x55, 0x8b, 0xec]
                {
                    functions.push((
                        self.base + p as u32,
                        self.instructions(self.base + p as u32, 768),
                    ));
                }
            }
        }
        let mut result = Vec::new();
        for &(address, ref code) in &functions {
            if !code
                .last()
                .is_some_and(|i| i.mnemonic() == Mnemonic::Ret && i.immediate16() == 8)
            {
                continue;
            }
            if !code.iter().any(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && i.op0_kind() == OpKind::Memory
                    && i.op1_kind() == OpKind::Immediate16
                    && command_ids.contains(&i.immediate16())
            }) {
                continue;
            }
            if !code
                .iter()
                .any(|i| i.mnemonic() == Mnemonic::Movsb && i.has_rep_prefix())
            {
                continue;
            }
            for (_, caller) in &functions {
                if !caller.iter().any(|i| {
                    i.mnemonic() == Mnemonic::Call && i.near_branch_target() == address as u64
                }) {
                    continue;
                }
                for call in caller.iter().filter(|i| {
                    i.mnemonic() == Mnemonic::Call && i.op0_kind() == OpKind::NearBranch32
                }) {
                    if let Some((slot, guard)) = self.context(call.near_branch32()) {
                        result.push(Candidate {
                            sender: address,
                            context_slot: slot,
                            initialized: guard,
                        });
                    }
                }
            }
        }
        result.sort_by_key(|c| (c.sender, c.context_slot));
        result.dedup_by_key(|c| (c.sender, c.context_slot));
        result
    }
}

impl Image<'_> {
    pub fn return_dispatch(&self) -> Option<u32> {
        let marker = b"Unable to handle JS function call. Not found.";
        let mut results = BTreeSet::new();
        for (offset, bytes) in self.data.windows(marker.len()).enumerate() {
            if bytes != marker {
                continue;
            }
            let pointer = (self.base + offset as u32).to_le_bytes();
            for &(start, end) in &self.executable {
                for (relative, word) in self.data[start..end].windows(4).enumerate() {
                    if word != pointer {
                        continue;
                    }
                    let reference = start + relative;
                    let begin = (start.max(reference.saturating_sub(8192))..reference)
                        .rev()
                        .find(|p| {
                            self.data[*p..*p + 3] == [0x55, 0x89, 0xe5]
                                || self.data[*p..*p + 3] == [0x55, 0x8b, 0xec]
                        });
                    let Some(begin) = begin else { continue };
                    let address = self.base + begin as u32;
                    let code = self.instructions(address, 8192);
                    if !code.iter().any(|i| {
                        i.op_count() > 1
                            && i.op1_kind() == OpKind::Immediate32
                            && i.immediate32() == u32::from_le_bytes(pointer)
                    }) {
                        continue;
                    }
                    if !code.iter().any(|i| {
                        i.memory_base() == Register::EBP && i.memory_displacement32() == 20
                    }) {
                        continue;
                    }
                    if code
                        .iter()
                        .filter(|i| i.mnemonic() == Mnemonic::Call)
                        .count()
                        < 3
                    {
                        continue;
                    }
                    results.insert(address);
                }
            }
        }
        (results.len() == 1).then(|| *results.first().unwrap())
    }
}
