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
    for flags in 0..1024 {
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
fn room_profile() {
    let Some(path) = std::env::var_os("SAMP_TEST_ROOM") else {
        return;
    };
    unsafe extern "C" {
        fn room_layout(module: HMODULE, sites: *mut *mut c_void) -> u32;
    }
    let name: Vec<_> = path.encode_wide().chain([0]).collect();
    unsafe {
        let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
        assert!(!image.is_null());
        let mut sites = [null_mut(); 9];
        assert_eq!(room_layout(image, sites.as_mut_ptr()), 511);
        for index in [0, 2, 3, 5, 7] {
            // Inert image only. No plugin entry point or callback is executed.
            MinHook::create_hook(sites[index], st_callback(0)).unwrap();
            MinHook::remove_hook(sites[index]).unwrap();
        }
        let mut second = [null_mut(); 9];
        assert_eq!(room_layout(image, second.as_mut_ptr()), 511);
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
            511
        );
        for (index, &site) in sites.iter().enumerate() {
            let pos = site as usize - image as usize;
            copy[pos] ^= 1;
            assert_eq!(
                room_layout(copy.as_mut_ptr().cast(), second.as_mut_ptr()),
                511 ^ (1 << index)
            );
            copy[pos] ^= 1;
        }
        FreeLibrary(image);
    }
}
#[test]
fn client_layout() {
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
            let detected = Client::open(std::path::Path::new(&path)).unwrap().profile;
            assert_eq!(detected.id, profile.id);
            assert_eq!(detected.methods, profile.methods, "{}", profile.id);
            let profile = &detected;
            let callbacks = callbacks(profile);
            assert_ne!(detected.rpc, 0);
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
    apply_settings(2, 1, 768, a);
    let b = next_profile();
    assert_eq!(take_settings(), 0);
    apply_settings(3, 2, 47, b);
    apply_settings(2, 1, 768, a);
    assert_eq!(unpack_action(take_settings()), (3, 2, 47));
    let profile = next_profile();
    apply_settings(3, 2, 47, b);
    assert_eq!(take_settings(), 0);
    for page in 0..PAGES.len() as i32 {
        for mode in 0..MODES.len() as i32 {
            for flags in 0..2048 {
                apply_settings(page, mode, flags, profile);
                assert_eq!(
                    unpack_action(take_settings()),
                    (page as usize, mode as usize, flags)
                );
            }
        }
    }
}
