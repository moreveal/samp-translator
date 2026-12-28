//! Recover the world text path from x86 calls and data flow. Relative targets,
//! function alignment, stack allocation and register choices can all change.
//! Only the shared font and an independently proved owner can authorize a draw.
use iced_x86::{Decoder, DecoderOptions, Instruction as Ins, Mnemonic as M, OpKind, Register as R};

const LABEL: u32 = 8;
const BUBBLE: u32 = 4;
const AMBIGUOUS: u32 = 16;

// Code offsets are relative to one readable executable span. The bridge
// converts them to addresses only after the whole route has been checked.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
struct Path {
    draw: usize,
    measure: usize,
    context: usize,
    line_return: usize,
    label_return: usize,
    bubble_return: usize,
    boxed_return: usize,
    context_args: usize,
}

fn memory(i: &Ins, offset: u32) -> bool {
    i.memory_displacement32() == offset
        && i.memory_base() != R::None
        && (i.op0_kind() == OpKind::Memory || i.op1_kind() == OpKind::Memory)
}
fn field(f: &[Ins], offset: u32) -> bool {
    f.iter()
        .any(|i| memory(i, offset) && !matches!(i.memory_base(), R::ESP | R::EBP))
}
fn stack(f: &[Ins], offset: u32) -> bool {
    f.iter()
        .any(|i| memory(i, offset) && i.memory_base() == R::EBP)
}
fn add_stride(f: &[Ins], stride: u32) -> bool {
    f.iter().any(|i| {
        i.mnemonic() == M::Add
            && i.op0_kind() == OpKind::Register
            && !matches!(i.op0_register(), R::ESP | R::EBP)
            && matches!(i.op1_kind(), OpKind::Immediate8to32 | OpKind::Immediate32)
            && i.immediate(1) as u32 == stride
    })
}
fn call(i: &Ins) -> Option<usize> {
    (i.mnemonic() == M::Call && i.op0_kind() == OpKind::NearBranch32)
        .then(|| i.near_branch32() as usize)
}
fn ret(i: &Ins, bytes: u16) -> bool {
    i.mnemonic() == M::Ret
        && if bytes == 0 {
            i.op_count() == 0
        } else {
            i.op0_kind() == OpKind::Immediate16 && i.immediate16() == bytes
        }
}
fn decode(code: &[u8], start: usize, end: usize) -> Vec<Ins> {
    let mut body = Vec::new();
    for i in Decoder::with_ip(32, &code[start..end], start as u64, DecoderOptions::NONE) {
        if i.is_invalid() || i.mnemonic() == M::Int3 {
            break;
        }
        body.push(i);
    }
    body
}

// A renderer consumes position, ARGB, byte range, two flags and size.
// The shadow and main passes use the same underlying font draw operation.
fn painter(f: &[Ins], size: usize) -> bool {
    let mut calls = f.iter().filter_map(call);
    let Some(shadow) = calls.next() else {
        return false;
    };
    shadow < size
        && calls.next() == Some(shadow)
        && calls.next().is_none()
        && [8, 12, 16, 20, 24, 28, 32].into_iter().all(|n| stack(f, n))
        && field(f, 4)
        && field(f, 8)
        && f.iter().any(|i| {
            i.mnemonic() == M::And
                && i.op1_kind() == OpKind::Immediate32
                && i.immediate32() == 0xff000000
        })
        && f.iter().any(|i| i.mnemonic() == M::Comiss && memory(i, 32))
}
fn metrics(f: &[Ins], size: usize) -> bool {
    let mut calls = f.iter().filter_map(call);
    calls.next().is_some_and(|dest| dest < size)
        && calls.next().is_none()
        && [8, 12, 16, 20, 24].into_iter().all(|n| stack(f, n))
        && f.iter().any(|i| i.memory_base() == R::ECX && memory(i, 4))
        && [(-1f32).to_bits(), f32::MAX.to_bits()]
            .into_iter()
            .all(|v| {
                f.iter().any(|i| {
                    i.mnemonic() == M::Mov
                        && i.memory_base() == R::ESP
                        && i.op1_kind() == OpKind::Immediate32
                        && i.immediate32() == v
                })
            })
        && f.iter().any(|i| i.mnemonic() == M::Comiss)
}

fn fonts(code: &[u8]) -> Result<(usize, usize), u32> {
    let mut draw = None;
    let mut measure = None;
    // Cheap return/constant filters before running the decoder on candidate
    // functions. A short null-font return can precede the full metrics path.
    for (end, bytes) in code.windows(3).enumerate() {
        if bytes[0] != 0xc2 || bytes[2] != 0 || !matches!(bytes[1], 20 | 28) {
            continue;
        }
        let is_draw = bytes[1] == 28;
        let begin = end.saturating_sub(384);
        let prefix = &code[begin..end];
        let marker = if is_draw {
            0xff000000u32
        } else {
            f32::MAX.to_bits()
        };
        if !prefix.windows(4).any(|p| p == marker.to_le_bytes()) {
            continue;
        }
        let Some(frame) = prefix
            .windows(3)
            .rposition(|p| p == [0x55, 0x8b, 0xec] || p == [0x55, 0x89, 0xe5])
        else {
            continue;
        };
        let start = begin + frame;
        let f = decode(code, start, end + 3);
        if !f
            .last()
            .is_some_and(|i| i.ip() as usize == end && ret(i, bytes[1] as u16))
        {
            continue;
        }
        if f.iter()
            .any(|i| i.mnemonic() == M::Ret && !ret(i, bytes[1] as u16))
        {
            continue;
        }
        let slot = if is_draw && painter(&f, code.len()) {
            &mut draw
        } else if !is_draw && metrics(&f, code.len()) {
            &mut measure
        } else {
            continue;
        };
        if slot.replace(start).is_some_and(|a| a != start) {
            return Err(AMBIGUOUS);
        }
    }
    Ok((draw.ok_or(0u32)?, measure.ok_or(1u32)?))
}

struct Graph<'a> {
    code: &'a [u8],
    // Direct call destinations give real entry points even when the compiler
    // omitted the frame pointer. Each edge is checked again by the decoder.
    edges: Vec<(usize, usize)>,
}
impl Graph<'_> {
    // Both operations must belong to the same renderer. A centered draw
    // consumes a measured width, subtracts it from X and paints the result.
    fn paired(&self, measure: usize, draw: usize) -> bool {
        let start = self.edges.partition_point(|&(_, target)| target < measure);
        self.edges[start..]
            .iter()
            .take_while(|&&(_, target)| target == measure)
            .any(|&(site, _)| {
                let mut adjusted = false;
                let end = (site + 224).min(self.code.len());
                for i in
                    Decoder::with_ip(32, &self.code[site..end], site as u64, DecoderOptions::NONE)
                {
                    if i.is_invalid() || matches!(i.mnemonic(), M::Ret | M::Int3) {
                        break;
                    }
                    if i.mnemonic() == M::Subss {
                        adjusted = true
                    }
                    if call(&i) == Some(draw) {
                        return adjusted;
                    }
                }
                false
            })
    }

    fn callers(
        &self,
        target: usize,
        pop: u16,
        limit: usize,
        mut visit: impl FnMut(usize, &[Ins], usize),
    ) {
        let first = self.edges.partition_point(|&(_, dest)| dest < target);
        for &(site, callee) in &self.edges[first..] {
            if callee != target {
                break;
            }
            let lo = self
                .edges
                .partition_point(|&(_, a)| a < site.saturating_sub(limit));
            let hi = self.edges.partition_point(|&(_, a)| a <= site);
            let mut last = None;
            for &(_, start) in &self.edges[lo..hi] {
                if last == Some(start) {
                    continue;
                }
                last = Some(start);
                let mut f = decode(self.code, start, (start + limit).min(self.code.len()));
                let Some(end) = f.iter().position(|i| i.mnemonic() == M::Ret) else {
                    continue;
                };
                if !ret(&f[end], pop) {
                    continue;
                }
                f.truncate(end + 1);
                if let Some(ix) = f
                    .iter()
                    .position(|i| i.ip() as usize == site && call(i) == Some(target))
                {
                    visit(start, &f, ix);
                }
            }
        }
    }
}

fn lines(f: &[Ins], ix: usize) -> bool {
    // Each line carries a string, length, half-width and color. The loop
    // consumes exactly one record and advances Y by the active font height.
    let before = &f[..ix];
    let after = &f[ix + 1..];
    let Some(base) = before
        .iter()
        .rev()
        .find(|i| i.mnemonic() == M::Subss && memory(i, 8))
        .map(Ins::memory_base)
    else {
        return false;
    };
    [0, 4, 12].into_iter().all(|n| {
        before
            .iter()
            .rev()
            .take(17)
            .any(|i| i.mnemonic() == M::Push && memory(i, n) && i.memory_base() == base)
    }) && add_stride(after, 16)
        && after
            .iter()
            .any(|i| i.mnemonic() == M::Addss && i.op1_kind() == OpKind::Memory)
        && after
            .iter()
            .any(|i| i.mnemonic() == M::Jne && i.near_branch32() < f[ix].ip32())
}
fn pool(f: &[Ins], ix: usize) -> bool {
    f[..ix]
        .iter()
        .any(|i| i.mnemonic() == M::Lea && memory(i, 2048 * 4))
        && f[..ix].iter().any(|i| call(i).is_some())
        && add_stride(&f[ix + 1..], 4)
        && f[ix + 1..]
            .iter()
            .any(|i| i.mnemonic() == M::Jne && i.near_branch32() < f[ix].ip32())
}
fn timed(f: &[Ins], ix: usize, life: u32, distance: u32) -> bool {
    let before = &f[..ix];
    let Some(timer) = before
        .iter()
        .position(|i| i.mnemonic() == M::Call && i.op0_kind() == OpKind::Memory)
    else {
        return false;
    };
    field(&before[..timer], life)
        && before[timer..]
            .iter()
            .any(|i| i.mnemonic() == M::Comiss && memory(i, distance))
        && before[timer..].iter().any(|i| i.mnemonic() == M::Jb)
        && before[timer..].iter().any(|i| i.mnemonic() == M::Ja)
}
#[derive(Default)]
struct Candidates {
    labels: Vec<Path>,
    bubbles: Vec<Path>,
}
impl Candidates {
    fn shared(&mut self, graph: &Graph, line: usize, path: Path) {
        // Boxed and plain styles share an owner. A compiler may merge their
        // final calls. Verify the owner and its callers for either layout.
        graph.callers(line, 4, 768, |owner, f, _| {
            if !field(f, 0x18)
                || !field(f, 0x64)
                || !field(f, 0x66)
                || f.iter().filter(|i| call(i) == Some(line)).count() > 2
            {
                return;
            }
            let context = Path {
                context: owner,
                context_args: 4,
                ..path
            };
            graph.callers(owner, 0, 384, |_, body, ix| {
                if pool(body, ix) {
                    self.labels.push(Path {
                        label_return: body[ix].next_ip() as usize,
                        ..context
                    })
                }
            });
            graph.callers(owner, 12, 384, |_, body, ix| {
                if timed(body, ix, 0x68, 0x5c) && field(body, 0x64) && field(body, 0x18) {
                    self.bubbles.push(Path {
                        bubble_return: body[ix].next_ip() as usize,
                        ..context
                    })
                }
            });
        });
    }

    fn legacy_bubbles(&mut self, graph: &Graph, center: usize, path: Path) {
        let mut plain = Vec::new();
        let mut boxed = Vec::new();
        graph.callers(center, 12, 768, |_, f, ix| {
            if !timed(f, ix, 0x18, 0x14) || !add_stride(&f[ix + 1..], 36) {
                return;
            }
            let Some(flag) = f[..ix]
                .iter()
                .rev()
                .take(7)
                .find(|i| i.mnemonic() == M::Push && i.op0_kind() == OpKind::Immediate8to32)
            else {
                return;
            };
            match flag.immediate8to32() {
                1 => plain.push(f[ix].next_ip() as usize),
                0 => boxed.push(f[ix].next_ip() as usize),
                _ => {}
            }
        });
        if plain.len() > 1 || boxed.len() > 1 {
            return;
        }
        if !plain.is_empty() || !boxed.is_empty() {
            self.bubbles.push(Path {
                context: center,
                context_args: 8,
                bubble_return: plain.first().copied().unwrap_or(0),
                boxed_return: boxed.first().copied().unwrap_or(0),
                ..path
            })
        }
    }

    fn unique(routes: &mut Vec<Path>) -> Option<Path> {
        routes.dedup();
        (routes.len() == 1).then(|| routes[0])
    }
}
fn discover(code: &[u8]) -> (u32, Path) {
    let (draw, measure) = match fonts(code) {
        Ok(pair) => pair,
        Err(status) => return (status, Path::default()),
    };
    let mut edges = Vec::new();
    for (site, bytes) in code.windows(5).enumerate() {
        if bytes[0] != 0xe8 {
            continue;
        }
        let dest =
            (site + 5).wrapping_add(u32::from_le_bytes(bytes[1..].try_into().unwrap()) as usize);
        if dest < code.len() {
            edges.push((site, dest))
        }
    }
    edges.sort_unstable_by_key(|&(_, dest)| dest);
    let graph = Graph { code, edges };
    if !graph.paired(measure, draw) {
        return (1, Path::default());
    }
    let base = Path {
        draw,
        measure,
        ..Default::default()
    };
    let mut found = Candidates::default();
    graph.callers(draw, 0, 512, |_, f, ix| {
        if pool(f, ix) && lines(f, ix) {
            found.labels.push(Path {
                label_return: f[ix].next_ip() as usize,
                ..base
            });
        }
    });
    graph.callers(draw, 8, 384, |entry, f, ix| {
        let path = Path {
            line_return: f[ix].next_ip() as usize,
            ..base
        };
        if lines(f, ix) {
            found.shared(&graph, entry, path)
        } else if [0x10, 0x14, 0x18, 0x1c, 0x20]
            .into_iter()
            .all(|n| field(f, n))
            && f[..ix]
                .iter()
                .any(|i| i.mnemonic() == M::Subss && memory(i, 0x18))
        {
            found.legacy_bubbles(&graph, entry, path);
        }
    });
    let label = Candidates::unique(&mut found.labels);
    let bubble = Candidates::unique(&mut found.bubbles);
    let mut path = bubble.or(label).unwrap_or(base);
    let mut flags = if bubble.is_some() { BUBBLE } else { 0 };
    if let Some(label) = label {
        if label.context_args == 0
            || (label.context == path.context && label.line_return == path.line_return)
        {
            path.label_return = label.label_return;
            flags |= LABEL;
        } else {
            return (AMBIGUOUS, base);
        }
    }
    (if flags == 0 { 2 } else { flags }, path)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn world_graph(code: *const u8, len: usize, out: *mut Path) -> u32 {
    if code.is_null() || out.is_null() || len < 128 || len > isize::MAX as usize {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(code, len) };
    let (status, path) = discover(bytes);
    unsafe { out.write(path) };
    status
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::HMODULE;
    unsafe extern "C" {
        fn world_text_layout(module: HMODULE, sites: *mut usize) -> u32;
        fn world_check_owners(sites: *const usize) -> bool;
    }
    pub(crate) unsafe fn layout(image: HMODULE) -> [usize; 8] {
        let mut sites = [0; 8];
        assert_eq!(
            unsafe { world_text_layout(image, sites.as_mut_ptr()) },
            LABEL | BUBBLE
        );
        assert!(unsafe { world_check_owners(sites.as_ptr()) });
        sites
    }

    pub(crate) fn check_copy(image: &mut [u8]) {
        let base = image.as_mut_ptr();
        let sites = unsafe { layout(base.cast()) };
        let [draw, measure, owner, line, label, bubble, boxed, args] = sites;
        assert!(matches!(args, 4 | 8));
        println!("World text verified with {args}-byte owner arguments");
        for site in [draw, measure, owner, line, label, bubble] {
            assert_ne!(site, 0);
            assert!((site - base as usize) < image.len());
        }
        let check = |bytes: &mut [u8]| unsafe {
            world_text_layout(bytes.as_mut_ptr().cast(), [0; 8].as_mut_ptr())
        };
        // Remove one call at a time in the inert copy. Independent owners
        // still work. An unrelated centered line must never inherit a route.
        for (addr, expected) in [
            (label, BUBBLE),
            (bubble, if boxed == 0 { LABEL } else { LABEL | BUBBLE }),
            (line, if args == 4 { 0 } else { LABEL }),
        ] {
            let at = addr - base as usize - 5;
            assert_eq!(image[at], 0xe8);
            let original = image[at..at + 5].to_vec();
            image[at..at + 5].fill(0x90);
            assert_eq!(check(image), expected, "missing edge at {at:x}");
            image[at..at + 5].copy_from_slice(&original);
        }
        if args == 4 {
            let start = owner - base as usize;
            let body = decode(image, start, start + 768);
            let draw_site = line - base as usize - 5;
            let branches: Vec<_> = body
                .iter()
                .take_while(|i| i.mnemonic() != M::Ret)
                .filter_map(|i| {
                    let target = call(i)?;
                    (target < draw_site
                        && draw_site - target <= 384
                        && decode(image, target, draw_site + 5)
                            .iter()
                            .take_while(|op| op.mnemonic() != M::Ret)
                            .any(|op| {
                                op.ip() as usize == draw_site
                                    && call(op) == Some(draw - base as usize)
                            }))
                    .then_some(i.ip() as usize)
                })
                .collect();
            assert!((1..=2).contains(&branches.len()));
            if branches.len() == 2 {
                for at in branches {
                    let original = image[at..at + 5].to_vec();
                    image[at..at + 5].fill(0x90);
                    assert_eq!(check(image), LABEL | BUBBLE);
                    image[at..at + 5].copy_from_slice(&original);
                }
            }
        }
        for site in [draw, measure] {
            let at = site - base as usize;
            let old = image[at];
            image[at] = 0xcc;
            assert_eq!(check(image), 0);
            image[at] = old;
        }
        assert_eq!(check(image), LABEL | BUBBLE);
        let pe = u32::from_le_bytes(image[60..64].try_into().unwrap()) as usize;
        let table =
            pe + 24 + u16::from_le_bytes(image[pe + 20..pe + 22].try_into().unwrap()) as usize;
        let count = u16::from_le_bytes(image[pe + 6..pe + 8].try_into().unwrap()) as usize;
        let mut covered = false;
        for section in image[table..table + count * 40].chunks_exact(40) {
            let start = u32::from_le_bytes(section[12..16].try_into().unwrap()) as usize;
            let len = u32::from_le_bytes(section[8..12].try_into().unwrap()) as usize;
            if !(start..start + len).contains(&(draw - base as usize)) {
                continue;
            }
            let code = &image[start..start + len];
            let mut shifted = vec![0x90; 11];
            shifted.extend_from_slice(code);
            let (flags, p) = discover(&shifted);
            assert_eq!(flags, LABEL | BUBBLE);
            assert_eq!(p.draw, draw - base as usize - start + 11);
            shifted.extend_from_slice(code);
            assert_eq!(discover(&shifted).0, AMBIGUOUS);
            covered = true;
        }
        assert!(covered);
    }
}
