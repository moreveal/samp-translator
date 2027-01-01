use super::*;

#[test]
fn discontinuous_screen_colors_require_a_verified_return_to_base() {
    use crate::pipeline::{Alignment, Answer, Engine};
    struct Local;
    impl Engine for Local {
        fn alignment(&self) -> Alignment {
            Alignment::Colors
        }
        fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
            assert_eq!(key, "\x1ePuerta \x1fazul.");
            Answer::Final("1:Blue\x1f32: \x1f0:door\x1f1:.")
        }
    }
    let mut palette = [0; 48];
    palette[16..19].copy_from_slice(&[240, 240, 240]);
    let white = BasePaint::from_rgb([240; 3], &palette).unwrap();
    assert_eq!(white.code(), "~w~");
    assert!(BasePaint::from_rgb([13; 3], &palette).is_none());
    assert!(BasePaint::from_rgb([0; 3], &palette).is_none());
    let field = Field::Global(0);
    let mut display = Display::default();
    for base in [None, Some(white)] {
        let req = display
            .replace_screen(
                Snapshot {
                    field,
                    surface: Surface::TextDraw { font: 1 },
                    raw: b"Puerta ~b~azul.",
                    page: Page::Cp1252,
                    profile: None,
                    until: None,
                },
                None,
                base,
            )
            .unwrap()
            .unwrap();
        let result = render(req.document(), &mut Local, 16, false);
        if base.is_none() {
            assert!(matches!(result, Output::Failed));
            continue;
        }
        let text = result.tagged(0xffffff).unwrap();
        assert_eq!(text, "~b~Blue~w~ door~b~.");
        assert!(display.complete(&req, text.clone(), Instant::now()));
        assert_eq!(
            screen_bytes(field, req.document(), &text, None).unwrap(),
            text.as_bytes()
        );
    }
}

#[test]
#[ignore = "requires the embedded release worker and test models"]
fn western_screen_cpu_uses_the_complete_phrase() {
    let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut service = Service::launch(root, "es-ru", false).unwrap();
    let mut display = Display::default();
    let start = Instant::now();
    for (field, surface) in [
        (Field::GameText(0), Surface::GameText),
        (Field::Personal(1), Surface::TextDraw { font: 1 }),
    ] {
        let raw = b"~w~C\x9esped ~g~cortado.";
        let req = display
            .replace_screen(
                Snapshot {
                    field,
                    surface,
                    raw,
                    page: Page::Cp1252,
                    profile: None,
                    until: Some(start + Duration::from_secs(120)),
                },
                None,
                None,
            )
            .unwrap()
            .unwrap();
        let tagged = loop {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(120));
            if service.ready {
                match render(req.document(), &mut service, 16, false) {
                    Output::Failed => panic!("missing CPU alignment"),
                    out @ Output::Final(_) => break out.tagged(0xffffff).unwrap(),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let aligned = &service.cache["\x1eCésped \x1fcortado."];
        let phrase: String = crate::alignment::decode(aligned, 2)
            .unwrap()
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert!(tagged.contains("~g~") && tagged.contains("~w~"));
        assert!(phrase.chars().any(|c| matches!(c, 'А'..='я')));
        assert_eq!(tagged.replace("~g~", "").replace("~w~", ""), phrase);
        assert!(display.complete(&req, tagged.clone(), Instant::now()));
        assert!(screen_bytes(field, req.document(), &tagged, Some(SAN_LTD)).is_some());
    }
}

#[test]
fn painted_screen_phrases_use_one_alignment_and_keep_native_controls() {
    use crate::pipeline::{Alignment, Answer, Engine};
    struct Model(Alignment, usize);
    impl Engine for Model {
        fn alignment(&self) -> Alignment {
            self.0
        }
        fn preserve_styles(&self) -> bool {
            true
        }
        fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
            self.1 += 1;
            let result = match key {
                "\x1eCésped \x1fcortado." => "0:Трава \x1f1:скошена.",
                "\x1eCésped\x1f cortado\x1f." => "0:Трава\x1f1: скошена\x1f2:.",
                "\x1eTarjeta \x1froja" => "1:Красная \x1f0:карта",
                "¡Logro conseguido!" => "Достижение получено!",
                "moneda" => "монета",
                "Usa" => "Нажми",
                _ => panic!("unexpected fragment {key:?}"),
            };
            Answer::Final(result)
        }
    }
    for (field, surface) in [
        (Field::GameText(0), Surface::GameText),
        (Field::GameText(4), Surface::GameText),
        (Field::Personal(1), Surface::TextDraw { font: 1 }),
        (Field::Global(0), Surface::TextDraw { font: 3 }),
    ] {
        for (raw, expected, queries) in [
            (b"C\x9Esped ~g~cortado.".as_slice(), "Трава ~g~скошена.", 1),
            (b"~w~C\x9Esped~g~ cortado~w~.", "~w~Трава~g~ скошена~w~.", 1),
            (
                b"~w~C\xe9sped ~g~~h~cortado.~w~",
                "~w~Трава ~g~~h~скошена.~w~",
                1,
            ),
            (b"~W~Tarjeta ~r~~h~roja", "~r~~h~Красная ~W~карта", 1),
            (
                b"~W~Tarjeta ~r~~h~roja~n~~w~Usa ~k~~PED_SPRINT~",
                "~r~~h~Красная ~W~карта~n~~w~Нажми ~k~~PED_SPRINT~",
                2,
            ),
            (
                b"~g~^Logro conseguido!~n~~w~+1 moneda",
                "~g~Достижение получено!~n~~w~+1 монета",
                2,
            ),
            (
                b"~w~Usa ~k~~PED_SPRINT~~n~C\x9Esped ~g~cortado.",
                "~w~Нажми ~k~~PED_SPRINT~~n~Трава ~g~скошена.",
                2,
            ),
        ] {
            for mode in [
                Alignment::Llm,
                Alignment::Colors,
                Alignment::ColorsAndIntegers,
            ] {
                let mut display = Display::default();
                let now = Instant::now();
                let until = Some(now + Duration::from_secs(3));
                let request = display
                    .replace(
                        Snapshot {
                            field,
                            surface,
                            raw,
                            page: Page::Cp1252,
                            profile: None,
                            until,
                        },
                        |_| panic!(),
                    )
                    .unwrap()
                    .unwrap();
                let doc = request.document();
                let mut model = Model(mode, 0);
                let translated = render(doc, &mut model, 16, false).tagged(0xffffff).unwrap();
                assert_eq!(model.1, queries);
                assert_eq!(translated, expected);
                assert_eq!(doc.raw(), raw);
                assert!(display.complete(&request, translated, now));
                let value = display.replacement(field, now, |_| true).unwrap();
                let bytes = screen_bytes(field, doc, value, Some(SAN_LTD)).unwrap();
                assert_eq!(
                    bytes.iter().filter(|&&b| b == b'~').count(),
                    raw.iter().filter(|&&b| b == b'~').count()
                );
            }
        }
    }
}
