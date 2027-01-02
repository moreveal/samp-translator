//! Native captions with an independently authored price or counter.
use super::*;
use std::ffi::CString;

const ITEMS: [(&str, &str, u32); 15] = [
    ("Bebida energetica", "Энергетический напиток", 50),
    ("Botella de Agua", "Бутылка воды", 60),
    ("Botella de Champag", "Бутылка шампанского", 280),
    ("Botella de Leche", "Бутылка молока", 50),
    ("Botella de Ron", "Бутылка рома", 230),
    ("Botella de Vino", "Бутылка вина", 170),
    ("Botella de Vodka", "Бутылка водки", 350),
    ("Botella de Whisky", "Бутылка виски", 290),
    ("Café", "Кофе", 60),
    ("Caja de Jugo de Ma", "Пакет сока", 120),
    ("Caja de Jugo de Na", "Коробка сока", 120),
    ("Caja de Leche", "Пакет молока", 120),
    ("Cerveza Pissh", "Пиво Pissh", 210),
    ("Copa de Champagne", "Бокал шампанского", 60),
    ("Copa de Vino", "Бокал вина", 40),
];

// Controlled responses belong exclusively to this loopback test. Different
// answers for similarly named items detect swapped IDs within and across batches.
pub(crate) fn reply(source: &str) -> &'static str {
    match source {
        "Bebidas" => "Напитки",
        "Pagina" => "Страница",
        "Botella_de_Agua" => "Вода",
        _ => {
            ITEMS
                .iter()
                .find(|e| e.0 == source)
                .expect("unexpected translation input")
                .1
        }
    }
}

#[test]
#[ignore = "requires installed es-en and en-ru worker models"]
fn grid_screen_cpu_routes_the_original_bytes_and_price() {
    let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let service = Service::installed(root.clone(), "es-ru").unwrap();
    check_grid(root, service, false);
}

pub(crate) fn check_grid(
    root: std::path::PathBuf,
    mut service: Service,
    online: bool,
) -> Vec<String> {
    let mode = MODES.iter().position(|m| m.0 == "es-ru").unwrap();
    let mut worker = Worker::default();
    let mut router = Router::default();
    configure(false);
    configure(true);
    let fields: &[(&[u8], u32)] = &[
        (b"Bebidas", 0),
        (b"Bebida energetica~n~$50", 1),
        (b"Botella de Agua~n~$60", 1),
        (b"Botella de Champag~n~$280", 1),
        (b"Botella de Leche~n~$50", 1),
        (b"Botella de Ron~n~$230", 1),
        (b"Botella de Vino~n~$170", 1),
        (b"Botella de Vodka~n~$350", 1),
        (b"Botella de Whisky~n~$290", 1),
        (b"Caf\x9e~n~$60", 1),
        (b"Caja de Jugo de Ma~n~$120", 1),
        (b"Caja de Jugo de Na~n~$120", 1),
        (b"Caja de Leche~n~$120", 1),
        (b"Cerveza Pissh~n~$210", 1),
        (b"Copa de Champagne~n~$60", 1),
        (b"Copa de Vino~n~$40", 1),
        (b"Pagina 0", 3),
        (b"Botella_de_Agua~n~$60", 1),
        (b"Botella de Agua~n~~w~$60", 1),
        (b"~w~Caf\xe9~n~~g~$60", 1),
        (b"Botella de Agua", 1),
        (b"~w~Botella de Agua~n~$60~w~", 1),
    ];
    let mut out = [0u8; 4097];
    let start = Instant::now();
    for frame in 1.. {
        assert!(service.poll() && start.elapsed() < Duration::from_secs(60));
        router.poll();
        let mut results = Vec::new();
        for (i, &(raw, role)) in fields.iter().enumerate() {
            let code = unsafe {
                st_gta_text(
                    2048 + i as u32,
                    frame,
                    role,
                    raw.as_ptr(),
                    raw.len() as u32,
                    out.as_mut_ptr(),
                )
            };
            results.push(if code != 0 {
                std::ffi::CStr::from_bytes_until_nul(&out)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            } else {
                String::new()
            });
        }
        let done = DRAWS.lock().unwrap().waiting.is_empty();
        if done || start.elapsed() > Duration::from_secs(45) {
            assert!(done);
            if online {
                assert_eq!(results[0], "Напитки");
                for (i, &(_, name, price)) in ITEMS.iter().enumerate() {
                    assert_eq!(results[i + 1], format!("{name}~n~${price}"), "field {i}");
                }
            }
            assert!(results[16].ends_with(" 0"));
            assert!(results[17].ends_with("~n~$60"));
            assert!(results[18].ends_with("~n~~w~$60"));
            assert!(results[19].starts_with("~w~") && results[19].ends_with("~n~~g~$60"));
            assert!(results[20].chars().any(|c| matches!(c, 'А'..='я')));
            assert!(results[21].starts_with("~w~") && results[21].ends_with("~n~$60~w~"));
            for (i, s) in results.iter().enumerate().take(16) {
                assert!(s.chars().any(|c| matches!(c, 'А'..='я')), "{i}: {s}");
                if i > 0 {
                    let end = fields[i].0.split(|&v| v == b'~').next_back().unwrap();
                    assert!(s.contains("~n~") && s.as_bytes().ends_with(end));
                }
            }
            configure(false);
            return results;
        }
        worker.tick(Page::Cp1252, mode, &root, &mut router, &mut service);
        std::thread::sleep(Duration::from_millis(3));
    }
    unreachable!()
}

#[test]
#[ignore = "requires a Direct3D 9 device and D3DX9"]
fn grid_screen_dx9_preserves_all_lines_and_roles() {
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let cells = ITEMS.map(|(_, s, price)| CString::new(format!("{s}~n~${price}")).unwrap());
    check_pixels("gpu-grid.bmp", cells);
}

#[test]
#[ignore = "requires es-en, en-ru and the Direct3D 9 fixture"]
fn grid_screen_dx9_paints_the_worker_results_without_substitution() {
    let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let service = Service::installed(root.clone(), "es-ru").unwrap();
    let texts = check_grid(root, service, false);
    let cells = std::array::from_fn(|i| CString::new(texts[i + 1].as_str()).unwrap());
    check_pixels("gpu-grid-model.bmp", cells);
}

fn check_pixels(filename: &str, cells: [CString; 15]) {
    use std::{os::windows::ffi::OsStrExt, path::PathBuf};
    crate::verified_fixture_fonts();
    unsafe extern "C" {
        fn st_check_grid(
            path: *const u16,
            original: *const *const u8,
            cells: *const *const u8,
        ) -> bool;
    }
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(filename);
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let raw = ITEMS.map(|(s, _, price)| {
        CString::new(
            Page::Cp1252
                .encode_chat(&format!("{s}~n~${price}"), 800)
                .unwrap(),
        )
        .unwrap()
    });
    let a = raw.each_ref().map(|s| s.as_ptr().cast());
    let b = cells.each_ref().map(|s| s.as_ptr().cast());
    assert!(unsafe { st_check_grid(file.as_ptr(), a.as_ptr(), b.as_ptr()) });
    let bmp = std::fs::read(path).unwrap();
    assert_eq!(bmp.len(), 54 + 1272 * 700 * 4);
    assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), -700);
    let pixel = |x: usize, y: usize| {
        let start = 54 + 4 * (1272 * y + x);
        &bmp[start..start + 3]
    };
    let check_ink = |left, top, w, h| {
        let mut solid = 0;
        for y in top..top + h {
            for x in left..left + w {
                let rgb = pixel(x, y);
                assert!(rgb.iter().all(|&c| c <= 225));
                solid += usize::from(rgb == [225; 3]);
            }
        }
        assert!(solid >= 8, "missing solid ink at {left}, {top}");
    };
    for top in [0, 85, 170, 255] {
        for x in [0, 398, 836] {
            check_ink(x, top, 398, 85);
        }
    }
    for i in 0..15 {
        let x = 15 + i % 5 * 250;
        let y = 366 + i / 5 * 88;
        let bg = if i == 7 {
            [54, 169, 179]
        } else {
            [158, 161, 164]
        };
        for line in y..y + 80 {
            for col in [0, 1, 2, 239, 240, 241] {
                assert_eq!(pixel(x + col, line), bg, "edge hit on tile {i}");
            }
        }
        check_ink(x, y + 14, 242, 22);
        check_ink(x + 70, y + 37, 102, 22);
        assert!(
            (y + 61..y + 80).all(|line| (x..x + 242).all(|col| pixel(col, line) == bg)),
            "extra row on tile {i}"
        );
    }
}
