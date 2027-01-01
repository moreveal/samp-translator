use super::*;
#[test]
fn echo_keeps_the_native_hover_and_raw_bytes() {
    let text = "{00FF00}Мне нужна машина";
    let page = Page::Cp1251;
    let raw = page.encode_chat(text, 128).unwrap();
    let doc = samp_text::Document::new(&raw, page, &[]).unwrap();
    let echo = doc.protect_echo(8..text.len(), "I need a car").unwrap();
    let row = client::Row {
        slot: 99,
        stamp: 1,
        body: raw.clone(),
        prefix: vec![],
        color: 0xffffff,
        prefix_color: 0,
    };
    let normal = prepare(row.clone(), &doc, None, None, false).unwrap();
    assert!(normal.joined.is_none());
    let mut prefixed = row.clone();
    prefixed.prefix = page.encode_chat("Гость", 24).unwrap();
    let with_prefix = prepare(prefixed, &doc, Some(&echo), None, false).unwrap();
    assert_eq!(with_prefix.tagged.to_str().unwrap(), text);
    assert_eq!(with_prefix.joined.unwrap().to_str().unwrap(), "Гость: Мне нужна машина");
    assert_eq!(with_prefix.original, normal.original);
    assert_eq!(with_prefix.display.to_str().unwrap(), "I need a car");
    let restored = prepare(row, &doc, Some(&echo), None, false).unwrap();
    assert_eq!(normal.original, normal.display);
    assert_eq!(restored.original, normal.original);
    assert_eq!(restored.raw, raw);
    assert_eq!(restored.spans, normal.spans);
    assert_eq!(restored.display.to_str().unwrap(), "I need a car");
    assert_eq!(restored.runs[0].color, 0x00ff00);
}

#[test]
fn chat_redraw_tracks_content_and_owner() {
    unsafe extern "C" {
        fn st_check_chat_version() -> bool;
    }
    assert!(unsafe { st_check_chat_version() });
}
#[test]
fn outgoing_rpc_preserves_routes_and_headers() {
    unsafe extern "C" {
        fn st_check_rpc() -> bool;
    }
    assert!(unsafe { st_check_rpc() });
}
#[test]
fn editor_preserves_ansi_and_unicode_characters() {
    unsafe extern "C" {
        fn st_check_editor_encoding() -> bool;
    }
    assert!(unsafe { st_check_editor_encoding() });
}

#[test]
fn screen_text_switch_is_independent_and_defaults_on() {
    let screen_text_enabled = |active: bool, flags, available| {
        Features(available).select(usize::from(active), flags).enabled & SCREEN_TEXT_OFF != 0
    };
    for flags in (0..1024).filter(|n| n & compat::PAUSED == 0) {
        assert!(screen_text_enabled(true, flags, SCREEN_TEXT_OFF));
        assert!(!screen_text_enabled(true, flags | SCREEN_TEXT_OFF, SCREEN_TEXT_OFF));
        assert!(!screen_text_enabled(false, flags, SCREEN_TEXT_OFF));
        assert!(!screen_text_enabled(true, flags, 815));
    }
}
#[test]
fn independent_features() {
    for mask in 0..8192 {
        let available = std::array::from_fn(|i| mask & (1 << i) != 0);
        let result = plan(available, false);
        assert_eq!(
            result.is_ok(),
            available[2] && (available[1] || available[10])
        );
        if let Ok((used, features)) = result {
            assert_eq!(features & 33, 33);
            assert!(used.iter().zip(available).all(|(&u, a)| !u || a));
            assert_ne!(used[1], used[10]);
            assert!(!used[0]);
            assert_eq!(used[11], !available[1] && available[11]);
            assert_eq!(used[12], !available[1] && available[12]);
            assert_eq!(used[10], available[10]);
            assert_eq!(features & 256 != 0, available[8]);
            assert_eq!(features & 512 != 0, available[8]);
            assert_eq!(features & 2 != 0, available[5] && available[6]);
            let (with_dxut, flags) = plan(available, true).unwrap();
            assert_eq!(with_dxut[5], available[5]);
            assert_eq!(flags & 2 != 0, available[5]);
        }
    }
}
#[test]
fn unavailable_world_switches_do_not_erase_player_choices() {
    for saved in [0, 4, 8, 12, 12 | OBJECT_TEXT] {
        let current = Features(1).save(saved, 1 | 16);
        assert_eq!(current, saved | 1 | 16);
        assert_eq!(Features(1 | 12 | OBJECT_TEXT).save(current, 1), 1);
    }
}

// Optional controls for the shared path. Another copy of ImGui should
// neither supply an unrelated panel nor suppress a verified renderer.
fn map_imgui_peers() {
    let Some(paths) = std::env::var_os("SAMP_TEST_IMGUI_PEERS") else { return };
    for path in std::env::split_paths(&paths) {
        assert!(path.is_absolute());
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let image = unsafe {
            LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES)
        };
        assert!(!image.is_null(), "cannot map optional UI image");
    }
}

#[test]
fn room_and_world_activation() {
    let Some(path) = std::env::var_os("SAMP_TEST_ROOM") else { return };
    // Test production enumeration and attachment in a disposable process.
    // No DLL initialization or host code runs. Only this process retains
    // the callbacks, so concurrent fixture cases cannot change its results.
    const CHILD: &str = "SAMP_TEST_INERT_ACTIVATION";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::tests::room_and_world_activation", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("room=0x1f world=0xc"),
            "{log}\n{}", String::from_utf8_lossy(&output.stderr));
        println!("{}", log.lines().find(|line| line.contains("room=0x1f world=0xc")).unwrap());
        return;
    }
    map_imgui_peers();
    let name: Vec<_> = path.encode_wide().chain([0]).collect();
    unsafe {
        let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
        assert!(!image.is_null());
        let start = std::time::Instant::now();
        let (mut world, mut reason) = (0, 0);
        let room = renderer_start(&mut world, &mut reason);
        println!("room={room:#x} world={world:#x} reason={reason} time={:?}", start.elapsed());
        assert_eq!((room,world,reason), (31,12,0));
        assert_ne!(DISPLAY_EVENTS.load(Ordering::Relaxed) &
            (1u64 << DisplayEvent::RoomEmitterReady as u32), 0, "missing counted span scope");
        assert_eq!(room_controls_status(), 3, "label measurement and drawing");
        assert_eq!(room_controls_extra(), 15, "list values, status rows, field captions and tabs");
        unsafe extern "C" {
            fn room_native_coverage_fixture() -> bool;
        }
        assert!(room_native_coverage_fixture(), "native coverage must skip all font hooks");
        assert!(room_font_pair_available(), "optional default face supplement");
        assert_eq!(room_font_status(), 3, "font registration and deferred refresh");
    }
}

#[test]
fn room_flow_activation() {
    let Some(path) = std::env::var_os("SAMP_TEST_FLOW") else { return };
    const CHILD: &str = "SAMP_TEST_FLOW_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::tests::room_flow_activation", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("flow=0x11 "),
            "{log}\n{}", String::from_utf8_lossy(&output.stderr));
        println!("{}", log.lines().find(|line| line.contains("flow=0x11 ")).unwrap());
        return;
    }
    map_imgui_peers();
    let name: Vec<_> = path.encode_wide().chain([0]).collect();
    unsafe {
        let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
        assert!(!image.is_null());
        let start = std::time::Instant::now();
        let (mut world, mut reason) = (0, 0);
        let room = renderer_start(&mut world, &mut reason);
        println!("flow={room:#x} controls={} extra={} time={:?}",
            room_controls_status(), room_controls_extra(), start.elapsed());
        assert_eq!(room, 17);
        assert_eq!(room_controls_status(), 3);
        assert_eq!(room_controls_extra(), 5);
        assert_eq!(room_font_status(), 5);
    }
}

#[test]
fn room_history_matches_complete_imgui_documents() {
    // The test owns a real ImGui context. Keep it away from other UI tests.
    const CHILD: &str = "SAMP_TEST_IMGUI_HISTORY_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native::tests::room_history_matches_complete_imgui_documents"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && log.contains("1 passed"),
            "{log}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }
    unsafe extern "C" {
        fn room_history_fixture() -> i32;
    }
    assert_eq!(unsafe { room_history_fixture() }, 0, "ImGui chat fixture line");
}

#[test]
fn room_font_refresh_preserves_selected_face_and_icons() {
    unsafe extern "C" {
        fn room_font_fixture() -> i32;
    }
    assert_eq!(unsafe { room_font_fixture() }, 0, "room font fixture line");
}

#[test]
fn room_controls_require_a_matched_label_measurement() {
    unsafe extern "C" {
        fn room_controls_fixture() -> i32;
    }
    assert_eq!(unsafe { room_controls_fixture() }, 0, "room label fixture line");
}

#[test]
fn room_profile() {
    let Some(path) = std::env::var_os("SAMP_TEST_ROOM") else {
        return;
    };
    unsafe extern "C" {
        fn room_layout(module: HMODULE, sites: *mut *mut c_void) -> u32;
        fn room_controls_layout(module: HMODULE, offsets: *mut u32) -> bool;
        fn room_font_layout(module: HMODULE, offsets: *mut u32) -> bool;
    }
    let name: Vec<_> = path.encode_wide().chain([0]).collect();
    unsafe {
        let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
        assert!(!image.is_null());
        let mut offsets = [0; 4];
        assert!(room_font_layout(image, offsets.as_mut_ptr()));
        let world = crate::world::tests::layout(image);
        for &site in &[world[0], world[2]] {
            MinHook::create_hook(site as *mut c_void, st_callback(0)).unwrap();
            MinHook::remove_hook(site as *mut c_void).unwrap();
        }
        let mut sites = [null_mut(); 5];
        assert_eq!(room_layout(image, sites.as_mut_ptr()), 31);
        for index in [0, 1, 3] {
            // Inert image only. No plugin entry point or callback is executed.
            MinHook::create_hook(sites[index], st_callback(0)).unwrap();
            MinHook::remove_hook(sites[index]).unwrap();
        }
        let mut second = [null_mut(); 5];
        assert_eq!(room_layout(image, second.as_mut_ptr()), 31);
        assert_eq!(sites, second);
        // A private, non-executable copy with no export directory should
        // resolve the same UI operations. Never change the loaded image.
        let file = std::fs::read(path).unwrap();
        let u32_at = |i| u32::from_le_bytes(file[i..i + 4].try_into().unwrap()) as usize;
        let pe = u32_at(60);
        let section_table = pe + 24 + (u32_at(pe + 20) & 65535);
        let mut copy = vec![0u8; u32_at(pe + 80)];
        let headers = u32_at(pe + 84);
        copy[..headers].copy_from_slice(&file[..headers]);
        copy[pe + 120..pe + 128].fill(0);
        for i in 0..(u32_at(pe + 4) >> 16) {
            let header = section_table + i * 40;
            if u32_at(header + 36) & 0x20000000 != 0 {
                let start = u32_at(header + 12);
                let len = u32_at(header + 8).min(u32_at(header + 16));
                let offset = u32_at(header + 20);
                copy[start..start + len].copy_from_slice(&file[offset..offset + len]);
            }
        }
        assert_eq!(
            room_layout(copy.as_mut_ptr().cast(), second.as_mut_ptr()),
            31
        );
        crate::world::tests::check_copy(&mut copy);
        for (index, &site) in sites.iter().enumerate() {
            let pos = site as usize - image as usize;
            copy[pos] ^= 1;
            assert_eq!(
                room_layout(copy.as_mut_ptr().cast(), second.as_mut_ptr()),
                31 ^ (1 << index)
            );
            copy[pos] ^= 1;
        }
        for i in 0..(u32_at(pe + 4) >> 16) {
            let header = section_table + i * 40;
            if u32_at(header + 36) & 0xe0000000 != 0x40000000 { continue; }
            let start = u32_at(header + 12);
            let len = u32_at(header + 8).min(u32_at(header + 16));
            let offset = u32_at(header + 20);
            copy[start..start + len].copy_from_slice(&file[offset..offset + len]);
        }
        let mut found = [0; 4];
        let base = copy.as_mut_ptr().cast();
        assert!(room_font_layout(base, found.as_mut_ptr()));
        assert_eq!(offsets, found);
        let mut controls = [0; 6];
        assert!(room_controls_layout(base, controls.as_mut_ptr()));
        assert!(controls.iter().all(|&x| x != 0));
        crate::room_layout::check_variants(&copy, controls[0]);
        // Change temporary stack allocation without changing the ABI.
        // This build reserves two scratch words by pushing ECX twice.
        let scratch = controls[0] as usize + 3;
        assert_eq!(&copy[scratch..scratch+2], &[0x51, 0x51]);
        copy[scratch..scratch+2].copy_from_slice(&[0x50, 0x52]);
        let mut varied = [0; 6];
        assert!(room_controls_layout(base, varied.as_mut_ptr()));
        assert_eq!(controls, varied);
        copy[scratch..scratch+2].fill(0x51);
        for (i, &site) in controls.iter().enumerate() {
            let pos = site as usize - if i >= 3 { 5 } else { 0 };
            let original = copy[pos];
            copy[pos] = 0xcc;
            let mut changed = [0; 6];
            assert_eq!(room_controls_layout(base, changed.as_mut_ptr()), i > 1);
            if i > 1 {
                assert_eq!(changed[i], 0);
                for other in 2..controls.len() {
                    if i != other { assert_eq!(changed[other], controls[other]); }
                }
            }
            assert!(room_font_layout(base, found.as_mut_ptr()));
            assert_eq!(room_layout(base, second.as_mut_ptr()), 31);
            copy[pos] = original;
        }
        let pair = offsets[3] as usize;
        assert_ne!(pair, 0);
        let ownership = pair + copy[pair..pair+128].windows(5)
            .position(|w| w == [0xc6,0x44,0x24,0x20,2]).unwrap() + 4;
        copy[ownership] = 1;
        assert!(room_font_layout(base, found.as_mut_ptr()));
        assert_eq!(found[3], 0);
        assert_eq!(room_layout(base, second.as_mut_ptr()), 31);
        copy[ownership] = 2;
        let reset = (u32_at(pe + 52) + offsets[2] as usize) as u32;
        let clear = copy.windows(31).position(|w| {
            w[..2] == [0x38, 0x1d] && w[2..6] == reset.to_le_bytes()
                && w[25..27] == [0x88, 0x1d] && w[27..] == reset.to_le_bytes()
        }).unwrap() + 25;
        for pos in [offsets[1] as usize, clear] {
            copy[pos] ^= 1;
            assert!(!room_font_layout(base, found.as_mut_ptr()));
            assert!(room_controls_layout(base, controls.as_mut_ptr()));
            assert_eq!(room_layout(base, second.as_mut_ptr()), 31);
            copy[pos] ^= 1;
        }
        FreeLibrary(image);
    }
}

#[test]
fn previous_room_image() {
    let Some(path) = std::env::var_os("SAMP_TEST_ROOM_MAPPED") else { return };
    let mut image = std::fs::read(path).unwrap();
    let pe = u32::from_le_bytes(image[60..64].try_into().unwrap()) as usize;
    let size = u32::from_le_bytes(image[pe+80..pe+84].try_into().unwrap()) as usize;
    assert!(size <= 64 * 1024 * 1024 && size >= image.len());
    image.resize(size, 0);
    unsafe extern "C" {
        fn room_layout(module: HMODULE, sites: *mut *mut c_void) -> u32;
    }
    let mut sites = [null_mut(); 5];
    assert_eq!(unsafe { room_layout(image.as_mut_ptr().cast(), sites.as_mut_ptr()) }, 31);
    unsafe extern "C" {
        fn room_controls_layout(module: HMODULE, offsets: *mut u32) -> bool;
        fn room_font_layout(module: HMODULE, offsets: *mut u32) -> bool;
    }
    let mut controls = [0; 6];
    let mut fonts = [0; 4];
    let base = image.as_mut_ptr().cast();
    assert!(unsafe {room_controls_layout(base, controls.as_mut_ptr())});
    assert!(controls.iter().all(|&x| x!=0), "{controls:x?}");
    assert!(unsafe {room_font_layout(base, fonts.as_mut_ptr())});
    assert_ne!(fonts[3], 0);
    crate::room_layout::check_variants(&image, controls[0]);
    crate::world::tests::check_copy(&mut image);
}

#[test]
fn alternate_material_client() {
    let Some(path) = std::env::var_os("SAMP_TEST_MATERIAL_CLIENT") else { return };
    let name: Vec<_> = path.encode_wide().chain([0]).collect();
    unsafe {
        let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
        assert!(!image.is_null());
        check_material_sites(image, "Alternate client");
        let p = crate::interfaces::identify(&std::fs::read(&path).unwrap()).unwrap();
        crate::gta::check_textdraw_layout(image as usize, p.screen);
        FreeLibrary(image);
    }
}
unsafe fn check_material_sites(module: HMODULE, id: &str) {
    unsafe extern "C" {
        fn material_text_discover(module: HMODULE, size: u32, sites: *mut *mut c_void) -> u32;
    }
    let mut sites = [null_mut(); 3];
    unsafe {
        assert_ne!(material_text_discover(module, 128, sites.as_mut_ptr()), 1);
        assert_eq!(material_text_discover(module, 0, sites.as_mut_ptr()), 1, "{id}");
        // The live DL image had a different DOS prefix. Keep the loader's
        // mapping intact and exercise the header checks on an empty image.
        let header = crate::client::copy::<4096>(module as usize).unwrap();
        let word = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as usize;
        let pe = word(60);
        let size = word(pe + 80);
        assert!((4096..=64 * 1024 * 1024).contains(&size));
        let mut empty = vec![0u8; size];
        empty[..4096].copy_from_slice(&header);
        empty[..4].fill(0);
        let base = empty.as_mut_ptr().cast();
        // Valid sections but no construction callback. Never enable on headers alone.
        assert_eq!(material_text_discover(base, size as u32, null_mut()), 2, "{id}");
        empty[pe] = 0;
        assert_eq!(material_text_discover(base, size as u32, null_mut()), 0, "{id}");
        for (index, &site) in sites.iter().enumerate() {
            assert!(!site.is_null());
            assert!(!sites[..index].contains(&site));
            MinHook::create_hook(site, st_callback(0))
                .unwrap_or_else(|e| panic!("{id} material callback {index}: {e:?}"));
            MinHook::remove_hook(site).unwrap();
        }
    }
    println!("{id} object material construction, binding and device loss verified");
}

#[test]
fn client_layout() {
    // The inert image and standalone editor share the native input binding.
    let _fixture = crate::surfaces::tests::FIXTURE.lock().unwrap();
    replacement::verify_delivery();
    let dir = std::env::var_os("SAMP_CLIENTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../target/clients"));
    for profile in &crate::profiles::PROFILES {
        let path = dir
            .join(profile.id)
            .join("samp.dll")
            .canonicalize()
            .unwrap()
            .into_os_string();
        let w: Vec<_> = path.encode_wide().chain([0]).collect();
        unsafe {
            // Standalone test process only. No DLL initialization or installed hooks.
            let module = LoadLibraryExW(w.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
            assert!(!module.is_null());
            check_material_sites(module, profile.id);
            let detected = Client::select([null_mut(), module]).unwrap().unwrap().1.profile;
            if profile.id == "DL" {
                let renamed = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/renamed-client-fixture.dll");
                std::fs::copy(&path, &renamed).unwrap();
                let name: Vec<_> = renamed.as_os_str().encode_wide().chain([0]).collect();
                let other = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
                assert!(!other.is_null() && other != module);
                assert_eq!(Client::select([other]).unwrap().unwrap().1.profile.id, profile.id);
                assert!(Client::select([module, other]).is_err());
                FreeLibrary(other);
                std::fs::remove_file(renamed).unwrap();
            }
            assert_eq!(detected.id, profile.id);
            assert_eq!(detected.methods, profile.methods, "{}", profile.id);
            let profile = &detected;
            let callbacks = callbacks(profile);
            assert_ne!(detected.rpc, 0);
            // Verify the live RakClient owner against the native dialog send,
            // independently of the RPC entry signature and callback creation.
            let send = crate::client::copy::<768>(module as usize + profile.methods[9]).unwrap();
            let mut owner = vec![0x8b, 0x0d]; // mov ecx, [CNetGame global]
            owner.extend_from_slice(&((module as usize + profile.net.0) as u32).to_le_bytes());
            match profile.rpc_offset {
                0 => owner.extend_from_slice(&[0x8b, 0x09]),
                offset @ 1..=127 => owner.extend_from_slice(&[0x8b, 0x49, offset as u8]),
                offset => {
                    owner.extend_from_slice(&[0x8b, 0x89]);
                    owner.extend_from_slice(&(offset as u32).to_le_bytes());
                }
            }
            owner.extend_from_slice(&[0x8b, 0x11]); // mov edx, [RakClient vtable]
            assert!(
                send.windows(owner.len()).any(|bytes| bytes == owner),
                "{} RPC owner", profile.id
            );
            // R2's host begins at +28, independently of its +24 RakClient.
            // These native connect instructions load the port and host passed
            // to RakClient::Connect. The R2 code has separated basic blocks.
            if let Some((port, host)) = match profile.id {
                "R2" => Some((0x230e41, 0x230e5a)),
                "R4" => Some((0x8952, 0x8959)),
                _ => None,
            } {
                let mut load_port = vec![0x8b, 0x8e];
                load_port.extend_from_slice(&((profile.net.1 + 517) as u32).to_le_bytes());
                assert!(
                    compat::matches(module as usize + port, &load_port),
                    "{} port", profile.id
                );
                assert!(
                    compat::matches(module as usize + host, &[0x8d, 0x56, profile.net.1 as u8]),
                    "{} host", profile.id
                );
            }
            let rpc = module as usize + detected.rpc;
            assert!(crate::interfaces::rpc_entry(&crate::client::copy::<98>(rpc).unwrap()));
            MinHook::create_hook(rpc as *mut c_void, st_callback(7)).unwrap();
            MinHook::remove_hook(rpc as *mut c_void).unwrap();
            unsafe extern "C" {
                fn st_check_prompt(module: *mut c_void, draw: usize, font: usize) -> bool;
            }
            let [draw, font] = [profile.methods[5], profile.methods[6]];
            assert!(st_check_prompt(module.cast(), draw, font), "{}", profile.id);
            assert!(!st_check_prompt(module.cast(), draw, font + 1));
            let entry = dxut(module, profile).expect("DXUT profile");
            crate::gta::check_layout(module as usize, profile.screen);
            crate::menu_bridge::check_layout(module as usize, profile.screen);
            crate::hud::check_layout(module as usize, profile.screen);
            MinHook::create_hook(entry, st_dxut()).unwrap();
            assert!(dxut(module, profile).is_some());
            MinHook::remove_hook(entry).unwrap();
            for (i, rva) in callbacks.iter().enumerate() {
                let ptr = (module as usize + rva) as *mut c_void;
                assert!(
                    !matches!(*ptr.cast::<u8>(), 0xe9 | 0xeb | 0xcc | 0xff),
                    "Unexpected entry at {rva:x}"
                );
                MinHook::create_hook(ptr, st_callback(i as u32))
                    .unwrap_or_else(|e| panic!("{} {rva:x}: {e:?}", profile.id));
                MinHook::remove_hook(ptr).unwrap();
            }
            // Simulate an existing owner of the dialog callback on the inert image.
            for busy in [
                vec![],
                vec![5, 9],
                vec![0, 1],
                vec![1, 11],
                vec![1, 12],
                vec![7, 8],
                vec![6],
                vec![7, 9],
            ] {
                for &i in &busy {
                    MinHook::create_hook(
                        module.add(callbacks[i]).cast(),
                        st_callback(i as u32),
                    )
                    .unwrap();
                }
                let mut log = String::new();
                let flags =
                    connect(module, &mut log, profile).unwrap_or_else(|e| panic!("{e}: {log}"));
                if busy.is_empty() {
                    assert_eq!(flags, 815, "{}: {log}", profile.id);
                }
                assert_ne!(flags & 1, 0);
                for i in [11, 12] {
                    assert_eq!(
                        log.contains(&format!("{}: queued", NAMES[i])),
                        busy.contains(&1) && !busy.contains(&i)
                    );
                }
                if !busy.contains(&5) {
                    assert!(log.contains("DXUT text active"), "{log}");
                    MinHook::remove_hook(entry).unwrap();
                }
                if busy.contains(&5) {
                    assert_eq!(flags & 2, 0);
                }
                if busy == [7, 9] {
                    assert_eq!(flags & 768, 768);
                }
                if busy.contains(&8) {
                    assert_eq!(flags & 768, 0);
                }
                for (i, &rva) in callbacks.iter().enumerate() {
                    let ptr = module.add(rva).cast();
                    if busy.contains(&i) || log.contains(&format!("{}: queued", NAMES[i])) {
                        MinHook::remove_hook(ptr).unwrap();
                    }
                }
            }
            st_bind(null_mut(), null_mut(), null_mut(), null_mut());
            FreeLibrary(module);
            println!(
                "{} callback layouts verified: {}",
                profile.id,
                callbacks.len()
            );
        }
    }
}
#[test]
fn settings_round_trip() {
    let a = next_profile();
    apply_settings(1, 768, a);
    let b = next_profile();
    assert_eq!(take_settings(), 0);
    apply_settings(2, 47, b);
    apply_settings(1, 768, a);
    assert_eq!(unpack_action(take_settings()), (2, 47));
    let profile = next_profile();
    apply_settings(2, 47, b);
    assert_eq!(take_settings(), 0);
    for mode in 0..MODES.len() as i32 {
        for flags in 0..=SETTINGS_MASK {
            apply_settings(mode, flags, profile);
            assert_eq!(unpack_action(take_settings()), (mode as usize, flags));
        }
    }
}
