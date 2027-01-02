//! Shop page with a signed edge byte. Preserve independent fields, a repeated
//! label, the Western atlas spelling of ú, authored breaks and amounts.
//! All displayed product names must be actual responses from the chosen service.
use super::*;
use std::ffi::{CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

const FIELDS: [&[u8]; 17] = [
    b"Comida",
    b"Aceite~n~$200",
    b"Arroz~n~$100",
    b"Az\xaacar~n~$100",
    b"Banana~n~$20",
    b"Bandeja con Almuer~n~$130",
    b"Bandeja con Donas~n~$90",
    b"Bandeja con Hambur~n~$120",
    b"Bandeja con Pizza~n~$140",
    b"Bistec~n~$60",
    b"Bistec Cocinado~n~$60",
    b"Bolsa de comida~n~$290",
    b"Caja de Cereales G~n~$120",
    b"Caja de Cereales G~n~$120",
    b"Caja de Pizza~n~$120",
    b"Calabaza~n~$200",
    b"Pagina 0",
];

const DRINKS: [&[u8]; 17] = [
    b"Bebidas",
    b"Bebida energetica~n~$50",
    b"Botella de Agua~n~$60",
    b"Botella de Champag~n~$280",
    b"Botella de Leche~n~$50",
    b"Botella de Ron~n~$230",
    b"Botella de Vino~n~$170",
    b"Botella de Vodka~n~$350",
    b"Botella de Whisky~n~$290",
    b"Caf\x9e~n~$60",
    b"Caja de Jugo de Ma~n~$120",
    b"Caja de Jugo de Na~n~$120",
    b"Caja de Leche~n~$120",
    b"Cerveza Pissh~n~$210",
    b"Copa de Champagne~n~$60",
    b"Copa de Vino~n~$40",
    b"Pagina 1",
];

#[test]
fn signed_page_preserves_the_atlas_accent_and_authored_break() {
    for (source, expected) in [
        (FIELDS[3], "Azúcar~n~$100"),
        (b"Az\xfacar~n~$100".as_slice(), "Azúcar~n~$100"),
        (DRINKS[9], "Café~n~$60"),
        (b"Caf\xe9~n~$60".as_slice(), "Café~n~$60"),
    ] {
        let before = source.to_vec();
        let mut display = Display::default();
        let request = display
            .replace_screen(
                Snapshot {
                    field: Field::Personal(3),
                    surface: Surface::TextDraw { font: 1 },
                    raw: source,
                    page: Page::Cp1252,
                    profile: None,
                    until: None,
                },
                None,
                None,
            )
            .unwrap()
            .unwrap();
        let document = request.document();
        assert_eq!(document.text(), expected);
        assert_eq!(source, before);
    }
}

pub(crate) fn render_page(root: PathBuf, mut service: Service, tag: &str) {
    let mode = MODES.iter().position(|m| m.0 == "es-ru").unwrap();
    let mut worker = Worker::default();
    let mut router = Router::default();
    configure(false);
    configure(true);
    let mut frame = 0;
    let mut first = None;
    for (name, page, fields) in [
        ("food", 0, FIELDS),
        ("drinks", 1, DRINKS),
        ("return", 0, FIELDS),
    ] {
        let mut visible: [String; 17] = std::array::from_fn(|_| String::new());
        let start = Instant::now();
        loop {
            frame += 1;
            assert!(service.poll() && start.elapsed() < Duration::from_secs(120));
            router.poll();
            for (i, &raw) in fields.iter().enumerate() {
                let (id, role) = match i {
                    0 => (64, 0),
                    16 => (65, 3),
                    _ => (2048 + i as u32, 1),
                };
                let mut out = [0u8; 4097];
                let code = unsafe {
                    st_gta_text(
                        id,
                        frame,
                        role,
                        raw.as_ptr(),
                        raw.len() as u32,
                        out.as_mut_ptr(),
                    )
                };
                visible[i] = if code == 0 {
                    String::new()
                } else {
                    CStr::from_bytes_until_nul(&out)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned()
                };
            }
            if DRAWS.lock().unwrap().waiting.is_empty() {
                break;
            }
            worker.tick(Page::Cp1252, mode, &root, &mut router, &mut service);
            std::thread::sleep(Duration::from_millis(4));
        }
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
        std::fs::create_dir_all(&folder).unwrap();
        // Only the synthetic corpus is recorded, never a live field.
        std::fs::write(folder.join(format!("{name}-{tag}.txt")), visible.join("\n")).unwrap();
        for (i, word) in visible.iter().enumerate() {
            assert!(!word.is_empty(), "no display for {i}");
            assert!(
                word.chars()
                    .any(|c| ('А'..='я').contains(&c) || c == 'ё' || c == 'Ё'),
                "field {i} did not reach the target language"
            );
            if (1..=15).contains(&i) {
                let (_, suffix) = word.split_once("~n~").expect("missing hard break");
                assert_eq!(
                    suffix.as_bytes(),
                    fields[i].rsplit(|&v| v == b'~').next().unwrap()
                );
            }
        }
        assert!(visible[16].ends_with(&format!(" {page}")));
        if page == 0 {
            assert_eq!(visible[12], visible[13]);
            if let Some(old) = &first {
                assert_eq!(old, &visible, "returning to page zero lost a stored answer");
            } else {
                first = Some(visible.clone());
            }
        } else {
            assert_ne!(visible[0], first.as_ref().unwrap()[0]);
        }
        let cells = visible.map(|s| CString::new(s).unwrap());
        check_page(folder.join(format!("gpu-{name}-{tag}.bmp")), fields, &cells);
    }
    if tag == "cpu" {
        // Keep a key binding, arrow, color and price in the same live field.
        // The resolver expands the key only at the subsequent native draw.
        let raw = b"~g~Agua ~u~ ~k~~PED_SPRINT~~n~$815";
        let mut translate = |id, raw: &[u8]| {
            let start = Instant::now();
            loop {
                frame += 1;
                assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
                router.poll();
                let mut out = [0; 4097];
                let code = unsafe {
                    st_gta_text(
                        id,
                        frame,
                        1,
                        raw.as_ptr(),
                        raw.len() as u32,
                        out.as_mut_ptr(),
                    )
                };
                if code != 0 {
                    assert_eq!(code, 2);
                    return CStr::from_bytes_until_nul(&out)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned();
                }
                worker.tick(Page::Cp1252, mode, &root, &mut router, &mut service);
                std::thread::sleep(Duration::from_millis(4));
            }
        };
        let value = translate(2049, raw);
        println!("CPU control fixture {value}");
        assert!(value.starts_with("~g~") && value.ends_with("~u~ ~k~~PED_SPRINT~~n~$815"));
        assert!(value.chars().any(|c| ('А'..='я').contains(&c)));

        let raw = b"Flechas ~k~~GO_FORWARD~ y ~k~~GO_BACK~ mueven, ~k~~GO_LEFT~ y ~k~~GO_RIGHT~ cambian de pesta\xf1a. ~k~~PED_SPRINT~ selecciona y cierra.";
        let value = translate(2050, raw);
        println!("CPU navigation control fixture {value}");
        assert!(value.chars().any(|c| ('А'..='я').contains(&c)));
        for key in ["GO_FORWARD", "GO_BACK", "GO_LEFT", "GO_RIGHT", "PED_SPRINT"] {
            assert_eq!(value.matches(&format!("~k~~{key}~")).count(), 1);
        }
        let source = CString::new(raw.as_slice()).unwrap();
        let translated = CString::new(value).unwrap();
        super::key_labels::exercise_tables(|index, caps, sheet| {
            unsafe extern "C" {
                fn st_check_bindings(
                    path: *const u16,
                    raw: *const i8,
                    translated: *const i8,
                    caps: *const *const i8,
                    visible: *mut u8,
                    sheet: *const u8,
                ) -> bool;
            }
            let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../target/preview/cpu-binding-{index}.bmp"));
            let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
            let labels = caps.map(|v| CString::new(v).unwrap());
            let ptrs = labels.each_ref().map(|s| s.as_ptr());
            let mut out = [0; 4097];
            assert!(unsafe {
                st_check_bindings(
                    path.as_ptr(),
                    source.as_ptr(),
                    translated.as_ptr(),
                    ptrs.as_ptr(),
                    out.as_mut_ptr(),
                    sheet.as_ptr(),
                )
            });
            let visible = CStr::from_bytes_until_nul(&out).unwrap().to_bytes();
            assert!(!visible.contains(&b'~'));
            for label in &labels {
                assert!(
                    visible
                        .windows(label.as_bytes().len())
                        .any(|s| s == label.as_bytes())
                );
            }
            println!("Navigation {index} preserved all five native labels");
        });
    }
    if tag == "online" {
        // Reuse a personal TextDraw while its previous value is in the
        // live model queue. Check every intervening frame, including the
        // first one after the delayed response was consumed.
        let mut observe = |raw: &[u8]| {
            frame += 1;
            let mut out = [0; 4097];
            let code = unsafe {
                st_gta_text(
                    2049,
                    frame,
                    1,
                    raw.as_ptr(),
                    raw.len() as u32,
                    out.as_mut_ptr(),
                )
            };
            (code != 0).then(|| CStr::from_bytes_until_nul(&out).unwrap().to_owned())
        };
        let start = Instant::now();
        let before = service.admitted;
        while service.admitted == before {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
            router.poll();
            assert!(observe(b"Chaqueta de cuero~n~$543").is_none());
            worker.tick(Page::Cp1252, mode, &root, &mut router, &mut service);
        }
        assert!(service.busy());
        let expected = first.as_ref().unwrap()[1].as_bytes();
        let mut shown = false;
        loop {
            let busy = service.busy();
            if let Some(value) = observe(FIELDS[1]) {
                assert_eq!(
                    value.to_bytes(),
                    expected,
                    "late reply overwrote the new owner"
                );
                shown = true;
            } else {
                assert!(
                    !shown,
                    "a completed caption disappeared while the response arrived"
                );
            }
            if !busy && shown {
                break;
            }
            assert!(service.poll() && start.elapsed() < Duration::from_secs(120));
            router.poll();
            worker.tick(Page::Cp1252, mode, &root, &mut router, &mut service);
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    configure(false);
    let raw = FIELDS[1];
    let mut out = [0; 4097];
    assert_eq!(
        unsafe {
            st_gta_text(
                2049,
                frame + 1,
                1,
                raw.as_ptr(),
                raw.len() as u32,
                out.as_mut_ptr(),
            )
        },
        0
    );
}

fn check_page(path: PathBuf, fields: [&[u8]; 17], visible: &[CString; 17]) {
    crate::verified_fixture_fonts();
    unsafe extern "C" {
        fn st_check_page(
            path: *const u16,
            source: *const *const u8,
            visible: *const *const u8,
            fractional: bool,
        ) -> bool;
    }
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let raw = fields.map(|s| CString::new(s).unwrap());
    let a = raw.each_ref().map(|s| s.as_ptr().cast());
    let b = visible.each_ref().map(|s| s.as_ptr().cast());
    assert!(
        unsafe { st_check_page(file.as_ptr(), a.as_ptr(), b.as_ptr(), false) },
        "the signed-edge page was rejected"
    );
    let reference = std::fs::read(&path).unwrap();
    // Save the view with fractional coordinates, as in the actual game.
    assert!(
        unsafe { st_check_page(file.as_ptr(), a.as_ptr(), b.as_ptr(), true) },
        "the fractional page was rejected"
    );
    let bmp = std::fs::read(path).unwrap();
    assert!(
        bmp == reference,
        "an extra filtering pass changed the nearest-pixel view"
    );
    assert_eq!(bmp.len(), 54 + 1272 * 720 * 4);
    let pixel = |x: usize, y: usize| {
        let start = 54 + 4 * (1272 * y + x);
        &bmp[start..start + 3]
    };
    for i in 0..15 {
        let x = 15 + i % 5 * 250;
        let y = 81 + i / 5 * 193;
        let bg = if i == 7 {
            [54, 169, 179]
        } else {
            [158, 161, 164]
        };
        for line in y..y + 183 {
            for col in [0, 1, 240, 241] {
                assert_eq!(pixel(x + col, line), bg, "edge hit on tile {i}");
            }
        }
        for band in [0..21, 22..41] {
            let mut bright = 0;
            let mut peak = 0;
            for row in band {
                for col in x..x + 242 {
                    let p = pixel(col, y + 125 + row);
                    if p.iter().all(|&c| c > 185) {
                        assert_eq!(p, [p[0]; 3], "ink tint at {i}");
                        peak = peak.max(p[0]);
                        bright += usize::from(p[0] >= 215);
                    }
                }
            }
            assert!(bright >= 12, "no bright body at {i}");
            assert_eq!(peak, 225, "live fill color lost on tile {i}");
        }
        assert!((y + 173..y + 183).all(|row| (x..x + 242).all(|col| pixel(col, row) == bg)));
    }
}

#[test]
#[ignore = "requires the Direct3D 9 fixture"]
fn signed_page_with_an_expanded_answer_keeps_the_second_row() {
    // All DX9 grid fixtures share native CFont state and the renderer cache.
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    // A real, previously observed verbose response. Keep it independent
    // of model sampling, batching, retries and the installed providers.
    let mut visible = FIELDS.map(|s| CString::new(s).unwrap());
    visible[0] = CString::new("Еда").unwrap();
    visible[3] = CString::new("Сахар~n~$100").unwrap();
    visible[9] = CString::new("Говядина, приготовленная на гриле~n~$60").unwrap();
    visible[10] = CString::new("Бистек, приготовленный на огне~n~$60").unwrap();
    visible[16] = CString::new("Страница 0").unwrap();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&folder).unwrap();
    check_page(folder.join("gpu-food-expanded.bmp"), FIELDS, &visible);
}

#[test]
#[ignore = "requires local es-en, en-ru and the Direct3D 9 fixture"]
fn signed_page_cpu_worker_and_dx9() {
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let service = Service::installed(root.clone(), "es-ru").unwrap();
    render_page(root, service, "cpu");
}

#[test]
#[ignore = "optional isolated MADLAD model and a real Direct3D 9 device"]
fn signed_page_gpu_worker_and_dx9() {
    let Some(path) = std::env::var_os("SAMP_TEST_PAGE_GPU_ROOT") else {
        println!("Optional offline GPU page check requires SAMP_TEST_PAGE_GPU_ROOT");
        return;
    };
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(path);
    let (service, _reverse) =
        Service::madlad(root.clone(), "es-ru", false, Arc::default()).expect("GPU worker");
    render_page(root, service, "gpu");
}
