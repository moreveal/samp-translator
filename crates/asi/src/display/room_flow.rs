//! Discover the ImGui text engine first. No chat row, message container,
//! launcher, or particular set of widgets is needed to observe text.
use super::*;

// Cheap rejection before indexing a complete code span. A measured
// width is rounded after the unbounded font metrics call. This filter
// does not identify a function or authorize a callback.
fn may_measure(bytes: &[u8]) -> bool {
    let literal = f32::MAX.to_le_bytes();
    bytes.windows(4).enumerate().any(|(n, word)| {
        word == literal
            && bytes[n + 4..]
                .windows(3)
                .take(64)
                .any(|w| w == [0xf3, 0x0f, 0x2c])
    })
}

fn cdecl(f: &[Ins]) -> bool {
    let mut exits = f.iter().filter(|i| i.mnemonic() == Ret).peekable();
    exits.peek().is_some() && exits.all(|i| i.op_count() == 0)
}

impl Code<'_> {
    // The settings adapter is optional. Only a panel with a position
    // argument and multiple captions using the same TextUnformatted is
    // eligible. The incoming log never depends on any of these callers.
    fn settings(&self, path: TextPath) -> Option<(u32, u32)> {
        let mut found = vec![];
        for (wrap, w) in self.parents(path.add, 512) {
            if !returns(&w, 0) || !reads(&w, 20, Movss) {
                continue;
            }
            for (layout, f) in self.parents(wrap, 2048) {
                if calls(&f).filter(|&(_, d)| d == path.measure).count() < 2 {
                    continue;
                }
                for (text, t) in self.parents(layout, 128) {
                    if !returns(&t, 0)
                        || !reads(&t, 4, Push)
                        || !reads(&t, 8, Push)
                        || unique(calls(&t)).is_none()
                    {
                        continue;
                    }
                    for (entry, s) in self.parents(text, 4096) {
                        if !returns(&s, 0)
                            || !reads(&s, 4, Push)
                            || calls(&s).filter(|&(_, d)| d == text).count() < 2
                            || s.iter().any(|i| {
                                memory(i)
                                    && i.memory_base() == EBP
                                    && (12..256).contains(&i.memory_displacement32())
                            })
                            || !self.parents(entry, 3072).iter().any(|(_, frame)| {
                                calls(frame).any(|(n, d)| {
                                    d == entry
                                        && frame[..n]
                                            .iter()
                                            .rev()
                                            .take(3)
                                            .any(|i| i.mnemonic() == Lea)
                                })
                            })
                        {
                            continue;
                        }
                        found.push((entry, self.begin_combo(&s, path).unwrap_or_default()));
                    }
                }
            }
        }
        unique(found.into_iter())
    }

    fn begin_combo(&self, panel: &[Ins], path: TextPath) -> Option<u32> {
        let mut options = std::collections::BTreeSet::new();
        for (n, d) in calls(panel) {
            if !panel[..n]
                .iter()
                .rev()
                .take(3)
                .all(|i| i.mnemonic() == Push)
            {
                continue;
            }
            let f = self.body(d, 2304);
            if cdecl(&f)
                && (reads(&f, 4, Mov) || reads(&f, 4, Push))
                && reads(&f, 8, Mov)
                && reads(&f, 12, Mov)
                && calls(&f).filter(|&(_, x)| x == path.measure).count() >= 2
                && calls(&f).any(|(_, x)| {
                    let p = self.body(x, 512);
                    self.visible(&p) && calls(&p).any(|(_, a)| a == path.add)
                })
            {
                options.insert(d);
            }
        }
        unique(options.into_iter())
    }
}

// The glyph writer advances the vertex and index buffers, then
// increments the active command's ElemCount. Recover the public command
// stride and field from this update, independently of AddText arity.
fn mesh(f: &[Ins]) -> Option<(u32, u32)> {
    let found = f.iter().enumerate().filter_map(|(n, i)| {
        if i.mnemonic() != Add
            || i.op0_kind() != OpKind::Memory
            || i.memory_base() == Register::None
            || i.memory_index() == Register::None
            || i.memory_index_scale() != 1
        {
            return None;
        }
        // The trailer grows when ImGui adds callback data. Derive
        // both sizes from the renderer. The consumer also checks the
        // clip, command boundaries and every emitted index at runtime.
        let tail = i.memory_displacement32().wrapping_neg();
        if !(12..=64).contains(&tail) || tail % 4 != 0 {
            return None;
        }
        let scales = f[..n].iter().rev().take(36).filter_map(|s| {
            if s.op0_register() != i.memory_index() && s.op0_register() != i.memory_base() {
                return None;
            }
            let stride = match s.mnemonic() {
                Shl if s.op1_kind() == OpKind::Immediate8 => {
                    1u32.checked_shl(s.immediate8() as u32)?
                }
                Imul if s.op_count() == 3
                    && matches!(s.op2_kind(), OpKind::Immediate8to32 | OpKind::Immediate32) =>
                {
                    s.immediate(2) as u32
                }
                _ => return None,
            };
            (stride % 4 == 0 && (tail + 28..=128).contains(&stride)).then_some(stride)
        });
        let stride = unique(
            scales
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter(),
        )?;
        Some((stride, stride - tail))
    });
    unique(found)
}

// A counted text scope forwards (position, color, UTF-8 data, byte count)
// to both ImGui passes. Some compilers inline the font selection. Confirm
// that both calls consume one span and the outline masks RGB. This signal
// is optional, independent of the editor and of the command buffer ABI.
impl Code<'_> {
    fn counted(&self, path: TextPath) -> Option<(u32, Vec<u32>)> {
        let mut wrappers = vec![];
        for (entry, f) in self.parents(path.add, 512) {
            if calls(&f).filter(|&(_, dest)| dest == path.add).count() != 2
                || !f
                    .iter()
                    .any(|i| i.mnemonic() == And && immediate(i, 0xff000000))
                || !reads(&f, 4, Push)
                || !reads(&f, 8, Mov)
                || !reads(&f, 12, Mov)
                || !reads(&f, 16, Mov)
            {
                continue;
            }
            if returns(&f, 0) && calls(&f).all(|(_, d)| d == path.add) {
                wrappers.push(entry);
            }
            if returns(&f, 28) {
                for (outer, w) in self.parents(entry, 192) {
                    if returns(&w, 0)
                        && unique(calls(&w)).is_some()
                        && [4, 8, 12, 16].iter().all(|&offset| reads(&w, offset, Push))
                    {
                        wrappers.push(outer);
                    }
                }
            }
        }
        let wrapper = unique(wrappers.into_iter())?;
        let sites =
            self.sites(wrapper)
                .iter()
                .copied()
                .filter_map(|site| {
                    let at = site.wrapping_sub(self.base) as usize;
                    let after = at + 5;
                    let suffix = self.body(site + 5, 24);
                    let cleanup = suffix.iter().take(2).any(|i| {
                        i.mnemonic() == Add && i.op0_register() == ESP && immediate(i, 16)
                    });
                    if !cleanup || after > self.bytes.len() {
                        return None;
                    }
                    // Only count spans carrying both length and color from the
                    // same owner. Ignore literal captions, computed lengths and
                    // unrelated callers even when they use the same font.
                    let matches = (at.saturating_sub(80)..at).any(|start| {
                        let mut decoder = Decoder::with_ip(
                            32,
                            &self.bytes[start..at],
                            u64::from(self.base) + start as u64,
                            DecoderOptions::NONE,
                        );
                        let mut pushes = 0;
                        let mut base = Register::None;
                        while decoder.can_decode() {
                            let i = decoder.decode();
                            match i.mnemonic() {
                                Push => {
                                    match pushes {
                                        0 if i.op0_kind() == OpKind::Memory
                                            && !global(&i)
                                            && !matches!(
                                                i.memory_base(),
                                                ESP | EBP | Register::None
                                            ) =>
                                        {
                                            base = i.memory_base()
                                        }
                                        1 if i.op0_kind() == OpKind::Register => {}
                                        2 if i.op0_kind() == OpKind::Memory
                                            && i.memory_base() == base => {}
                                        3 if i.op0_kind() == OpKind::Register
                                            || (i.op0_kind() == OpKind::Memory
                                                && matches!(i.memory_base(), ESP | EBP)) => {}
                                        _ => return false,
                                    }
                                    pushes += 1;
                                }
                                Movss | Addss | Lea | Mov | Nop if pushes != 0 => {}
                                _ => return false,
                            }
                        }
                        pushes == 4
                    });
                    matches.then_some(site + 5)
                })
                .collect::<Vec<_>>();
        (!sites.is_empty() && sites.len() <= 8).then_some((wrapper, sites))
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn room_find_engine(start: *const u8, len: usize, out: *mut [u32; 24]) -> bool {
    let bytes = unsafe { std::slice::from_raw_parts(start, len) };
    if !may_measure(bytes) {
        return false;
    }
    let code = Code::new(bytes, start as u32);
    let Some(path) = code.text_path() else {
        return false;
    };
    let (stride, element) = mesh(&code.body(path.render, 6144)).unwrap_or_default();
    let (settings, preview) = if path.extended {
        (0, 0)
    } else {
        code.settings(path).unwrap_or_default()
    };
    let a = code.dynamic(path, settings).unwrap_or_default();
    let mut optional = 0;
    if settings != 0
        || (path.extended && code.labels(path).is_some_and(|s| s[6] != 0 || s[11] != 0))
    {
        optional |= 1;
    }
    if a.push != 0 || (path.extended && code.fonts().is_some()) {
        optional |= 2;
    }
    unsafe {
        let (wrapper, callers) = code.counted(path).unwrap_or_default();
        *out = [
            path.measure,
            path.add,
            path.extended as u32,
            settings,
            preview,
            a.push,
            optional,
            a.panel,
            a.io,
            a.font,
            a.add,
            a.remove,
            a.contains,
            stride,
            element,
            wrapper,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        (&mut *out)[16..16 + callers.len()].copy_from_slice(&callers);
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_code(var: &str, check: impl FnOnce(Code<'_>)) {
        let Some(file) = std::env::var_os(var) else {
            return;
        };
        let image = std::fs::read(file).unwrap();
        let word = |i| u32::from_le_bytes(image[i..i + 4].try_into().unwrap()) as usize;
        let pe = word(60);
        let headers = pe + 24 + (word(pe + 20) & 65535);
        let section = (0..word(pe + 4) >> 16)
            .map(|i| headers + i * 40)
            .filter(|&i| word(i + 36) & 0x20000000 != 0)
            .max_by_key(|&i| word(i + 16))
            .unwrap();
        let start = if var == "SAMP_TEST_ROOM_MAPPED" {
            word(section + 12)
        } else {
            word(section + 20)
        };
        let data = &image[start..start + word(section + 16)];
        check(Code::new(data, word(section + 12) as u32));
    }

    #[test]
    fn room_mesh_uses_the_renderers_stride_and_command_tail() {
        let layout = |stride, tail: u8| {
            let code = [
                0x6b,
                0xc9,
                stride,
                0x01,
                0x44,
                0x0a,
                tail.wrapping_neg(),
                0xc3,
            ];
            mesh(&Code::new(&code, 0x1000).body(0x1000, code.len()))
        };
        assert_eq!(layout(52, 20), Some((52, 32)));
        assert_eq!(layout(44, 16), Some((44, 28)));
        assert_eq!(layout(40, 16), None);
        assert_eq!(layout(60, 17), None);
        assert_eq!(layout(52, 4), None);
    }

    #[test]
    fn previous_counted_scope() {
        with_code("SAMP_TEST_ROOM_MAPPED", |code| {
            let t = code.text_path().unwrap();
            let (_, sites) = code.counted(t).expect("counted historical layout");
            assert_eq!(sites.len(), 5);
        });
    }

    #[test]
    fn room_shared_text() {
        for (var, extended) in [("SAMP_TEST_ROOM", true), ("SAMP_TEST_FLOW", false)] {
            with_code(var, |code| {
                let t = code.text_path().expect(var);
                assert_eq!(t.extended, extended);
                if extended {
                    let (_, sites) = code.counted(t).expect("counted text scope");
                    assert_eq!(sites.len(), 2);
                } else {
                    assert!(code.counted(t).is_none());
                }
                assert!(may_measure(code.bytes));
                let render = code.body(t.render, 6144);
                let layout = mesh(&render).expect("glyph command");
                assert_eq!(layout, if extended { (40, 28) } else { (64, 40) });
                assert!(mesh(&[render.clone(), render].concat()).is_none());
                if !extended {
                    let (panel, preview) = code.settings(t).expect("settings");
                    assert_ne!(preview, 0, "preview");
                    let atlas = code.dynamic(t, panel).expect("atlas");
                    assert_ne!(atlas.panel, 0);
                    assert_ne!(code.dynamic(t, 0).unwrap().push, atlas.panel);
                }
                // Neither a relocated image nor a missing label, combo or
                // atlas operation may change the remaining text path.
                let mut padded = vec![0x90; 13];
                padded.extend_from_slice(code.bytes);
                let delta = 0x1000_0000;
                let shift = delta + 13;
                let moved = Code::new(&padded, code.base + delta);
                let new = moved.text_path().unwrap();
                assert_eq!((t.measure + shift, t.add + shift), (new.measure, new.add));
                assert_eq!(mesh(&moved.body(new.render, 6144)), Some(layout));
                if extended {
                    let (wrapper, sites) = code.counted(t).unwrap();
                    let (relocated, callers) = moved.counted(new).unwrap();
                    assert_eq!(relocated, wrapper + shift);
                    assert_eq!(callers, sites.iter().map(|s| s + shift).collect::<Vec<_>>());
                    let mut changed = code.bytes.to_vec();
                    changed[(wrapper - code.base) as usize] = 0xcc;
                    let stripped = Code::new(&changed, code.base);
                    assert!(stripped.counted(t).is_none());
                    assert_eq!(stripped.text_path(), Some(t));
                }
                if !extended {
                    let (panel, combo) = code.settings(t).unwrap();
                    let a = code.dynamic(t, panel).unwrap();
                    let mut changed = code.bytes.to_vec();
                    changed[(panel - code.base) as usize] = 0xcc;
                    let stripped = Code::new(&changed, code.base);
                    assert!(stripped.settings(t).is_none());
                    assert_eq!(stripped.text_path(), Some(t));
                    assert_eq!(stripped.dynamic(t, 0).unwrap().push, a.push);
                    for site in [combo, a.push, a.add, a.remove, a.contains] {
                        let mut changed = code.bytes.to_vec();
                        changed[(site - code.base) as usize] = 0xcc;
                        let stripped = Code::new(&changed, code.base);
                        assert_eq!(stripped.text_path(), Some(t));
                        if site == combo {
                            assert_eq!(stripped.settings(t), Some((panel, 0)));
                        } else {
                            assert!(stripped.dynamic(t, panel).is_none());
                        }
                    }
                }
                padded.extend([0xcc; 32]);
                padded.extend_from_slice(code.bytes);
                assert!(Code::new(&padded, code.base + delta).text_path().is_none());
                let sites = code.labels(t).expect(var);
                assert!(sites[..4].iter().all(|&s| s != 0));
                assert!(sites[9] != 0 && sites[10] != 0);
            });
        }
    }
}
