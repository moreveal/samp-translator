use samp_text::{
    Page::{self, *},
    detection::Detector,
};

const RU: [&str; 6] = [
    "Привет всем игрокам!",
    "Где находится вокзал?",
    "Забери меня у магазина",
    "Едем на центральный рынок",
    "Вы получили награду",
    "Выберите пункт назначения",
];
const KO: [&str; 6] = [
    "안녕하세요 여러분",
    "지금 어디에 있어요",
    "같이 게임을 해요",
    "자동차를 가져와 주세요",
    "친구들과 만나요",
    "기차역에서 기다릴게요",
];

fn feed(d: &mut Detector, page: Page, lines: &[&str], hint: &str) {
    for s in lines {
        let bytes = page
            .encode_display(s, 512)
            .unwrap_or_else(|_| panic!("{page:?} {s}"));
        d.observe(&bytes, hint);
    }
}

#[test]
fn international_streams() {
    let mut failures = Vec::new();
    for (page, lines) in [
        (Cp1251, &RU[..]),
        (Cp949, &KO),
        (Utf8, &RU),
        (
            Cp1250,
            &[
                "Čekam te kod škole",
                "Zašto nećeš doći",
                "Još ćemo se čuti",
                "Šta znači ovo",
            ],
        ),
        (
            Cp1252,
            &[
                "Hvar er næsta stöð",
                "Það er ágætis veður",
                "Hvenær kemur þú heim",
            ],
        ),
        (
            Cp1253,
            &[
                "Καλημέρα σε όλους",
                "Πού βρίσκεται ο σταθμός",
                "Περιμένω το λεωφορείο",
            ],
        ),
        (
            Cp1254,
            &[
                "Şehir dışında görüşürüz",
                "Işığı açar mısın",
                "Çağrı için teşekkürler",
            ],
        ),
        (
            Cp1255,
            &["בוקר טוב לכולם", "איפה נמצאת התחנה", "מחכה ליד החנות"],
        ),
        (
            Cp1256,
            &[
                "مرحبا بكم في المدينة",
                "انتظرني عند المحطة",
                "أين توجد السيارة",
            ],
        ),
        (
            Cp1257,
            &[
                "Šiandien grįšiu vėliau",
                "Ačiū už pagalbą",
                "Ar gali nuvežti į stotį",
            ],
        ),
        (
            Cp1258,
            &[
                "Tôi đang ơ\u{309} đây",
                "Đươ\u{300}ng đi đê\u{301}n đâu",
                "Ca\u{309}m ơn ba\u{323}n nhiê\u{300}u",
            ],
        ),
        (Cp874, &["สวัสดีทุกคน", "ยินดีต้อนรับ", "คุณอยู่ที่ไหน"]),
        (
            Cp932,
            &[
                "こんにちは世界",
                "駅までお願いします",
                "今日はいい天気ですね",
            ],
        ),
        (
            Cp936,
            &["欢迎来到我们的服务器", "请在车站等我", "你今天去哪里"],
        ),
        (
            Cp950,
            &["歡迎來到我們的伺服器", "請在車站等我", "你今天去哪裡"],
        ),
    ] {
        let mut d = Detector::default();
        feed(&mut d, page, lines, "ru");
        if d.confirmed() != Some(page) {
            failures.push((page, d.confirmed()));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn western_accents_do_not_turn_spanish_into_baltic_or_central_european_text() {
    for lines in [
        ["El taxi está aquí", "Te buscan en la comisaría", "Sigue por esta vía", "Tienes un día libre"],
        ["Está cerrado", "Vuelve más tarde", "Espera al mecánico", "Ya vendrá"],
        ["El vehículo está aquí", "La policía llegó", "Sigue por esta vía", "Tienes un día libre"],
        ["Más información", "Tu saldo aumentó", "Estás en la estación", "Sal de aquí"],
        ["¿Cómo te llamas?", "¿Dónde estamos?", "¿Cuándo vuelve?", "¡Sí, ya llegué!"],
    ] {
        let mut d = Detector::default();
        for line in lines {
            feed(&mut d, Cp1252, &[line], "es");
            assert_eq!(d.active("es"), Cp1252, "{line}");
        }
    }
}

#[test]
fn outgoing_alternative_needs_recent_evidence_and_cannot_replace_a_trusted_page() {
    let mut d = Detector::default();
    let baltic = ["Šiandien grįšiu vėliau", "Ačiū už pagalbą", "Ar gali nuvežti į stotį"];
    feed(&mut d, Cp1257, &baltic, "es");
    assert_eq!(d.confirmed(), Some(Cp1257));
    assert_eq!(d.outgoing_alternative("es"), None);
    let western = ["¿Cómo estás?", "¿Dónde vives?", "¡Qué frío!", "¿Ya llegó el autobús?"];
    feed(&mut d, Cp1252, &western, "es");
    assert_eq!(d.outgoing_alternative("es"), Some(Cp1252));
    assert_eq!(d.active("es"), Cp1257);
    assert_eq!(d.outgoing_alternative("ru"), None);
    assert_eq!(Detector::new(Some(Cp1257)).outgoing_alternative("es"), None);
}

#[test]
fn ambiguity_noise_and_spam_never_confirm() {
    let mut d = Detector::default();
    for n in 0..200 {
        d.observe(format!("hello {n}").as_bytes(), "ru");
        d.observe(&[0x01, 0x82, 0xaf, 0xff, n], "ru");
        d.observe(&[0xff, 0xff, 0xff, 0xff, 0xff, n], "ru");
        feed(
            &mut d,
            Cp1251,
            &[&format!("{{{n:06x}}}До конца осталось {n} секунд")],
            "ru",
        );
    }
    feed(
        &mut d,
        Cp1252,
        &[
            "Café ouvert",
            "École centrale",
            "Ma journée",
            "Ferme le café",
        ],
        "fr",
    );
    assert_eq!(d.confirmed(), None);
}

#[test]
fn wrong_hint_mixed_traffic_reconnect_and_real_switch() {
    let mut d = Detector::new(Some(Cp1252));
    assert_eq!(d.active("ko"), Cp1252);
    feed(&mut d, Cp1251, &RU, "ko");
    assert_eq!(d.confirmed(), Some(Cp1251));
    for n in 0..36 {
        let (page, line) = if n % 2 == 0 {
            (Cp949, KO[n % 6])
        } else {
            (Cp1251, RU[n % 6])
        };
        feed(
            &mut d,
            page,
            &[&format!("{line} {}", (b'a' + (n / 2) as u8) as char)],
            "ko",
        );
        assert_eq!(d.active("ko"), Cp1251);
    }
    feed(&mut d, Utf8, &RU[..1], "ko");
    assert_eq!(d.active("ko"), Cp1251);
    feed(&mut d, Utf8, &RU[1..], "ko");
    feed(
        &mut d,
        Utf8,
        &[
            "Приезжай на площадь",
            "Нужна новая машина",
            "Кто может подвезти",
            "Остановите автобус",
        ],
        "ko",
    );
    assert_eq!(d.confirmed(), Some(Utf8));
    let mut next = Detector::new(d.trusted());
    assert_eq!(next.confirmed(), None);
    feed(&mut next, Cp949, &KO, "ru");
    assert_eq!(next.confirmed(), Some(Cp949));
}

#[test]
fn shared_repertoire_and_binary_noise() {
    let mut d = Detector::default();
    feed(
        &mut d,
        Cp1252,
        &[
            "Où est la gare près du marché",
            "Ça coûte déjà très cher",
            "Il fait très chaud à côté",
            "Le garçon va à l'école",
        ],
        "fr",
    );
    assert_eq!(d.confirmed(), None);
    let mut state = 0x915254a3_u32;
    for len in [6, 12, 32, 100] {
        let mut d = Detector::default();
        for _ in 0..500 {
            let bytes: Vec<u8> = (0..len)
                .map(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    (state >> 24) as u8 | 128
                })
                .collect();
            d.observe(&bytes, "ru");
            assert_eq!(d.confirmed(), None, "{len}");
        }
    }
}

#[test]
fn old_lead_expires_and_an_isolated_line_never_switches() {
    let mut d = Detector::default();
    for letter in 'a'..='z' {
        feed(
            &mut d,
            Cp1251,
            &[&format!("Передайте сообщение в отдел {letter}")],
            "en",
        );
    }
    assert_eq!(d.confirmed(), Some(Cp1251));
    for _ in 0..500 {
        feed(&mut d, Utf8, &["Случайная строка на другом языке"], "en");
        assert_eq!(d.confirmed(), Some(Cp1251));
    }
    for line in RU.into_iter().chain(KO) {
        feed(&mut d, Utf8, &[line], "en");
    }
    assert_eq!(d.confirmed(), Some(Utf8));
    for letter in 'a'..='z' {
        feed(
            &mut d,
            Cp1251,
            &[&format!("У входа в здание {letter} стоит машина")],
            "en",
        );
    }
    assert_eq!(d.confirmed(), Some(Cp1251));
}
fn unique(d: &mut Detector, page: Page, base: &str, range: std::ops::Range<usize>) {
    for n in range {
        let a = char::from(b'a' + (n / 26) as u8);
        let b = char::from(b'a' + (n % 26) as u8);
        feed(d, page, &[&format!("{base} {a}{b}")], "ko");
    }
}

#[test]
fn confidence_survives_reconnect_and_wakes_only_on_sustained_corruption() {
    let mut d = Detector::default();
    unique(&mut d, Cp1251, RU[0], 0..99);
    assert_eq!(d.confirmed(), Some(Cp1251));
    assert_eq!(d.trusted(), None);
    unique(&mut d, Cp1251, RU[1], 99..100);
    assert_eq!(d.trusted(), Some(Cp1251));
    let mut d = Detector::new(d.trusted());
    unique(&mut d, Cp1251, RU[2], 0..220);
    for n in 0..300 {
        d.observe(format!("hello {n}").as_bytes(), "en");
        feed(
            &mut d,
            Utf8,
            &[&format!("{{{n:06x}}}Иностранная строка {n}")],
            "ru",
        );
    }
    assert_eq!(d.trusted(), Some(Cp1251));
    unique(&mut d, Cp1251, RU[3], 0..6);
    feed(&mut d, Utf8, &RU[..2], "ru");
    assert_eq!(d.trusted(), Some(Cp1251));
    feed(&mut d, Utf8, &RU[2..3], "ru");
    assert_eq!(d.trusted(), None);
    assert_eq!(d.active("ru"), Cp1251);
    feed(&mut d, Utf8, &RU[3..], "ru");
    assert_eq!(d.confirmed(), Some(Utf8));
    unique(&mut d, Utf8, RU[4], 0..110);
    assert_eq!(d.trusted(), Some(Utf8));
    unique(&mut d, Utf8, "Café", 0..10);
    unique(&mut d, Utf8, "Wait…", 0..10);
    assert_eq!(d.trusted(), Some(Utf8));
    feed(&mut d, Cp1251, &RU, "ko");
    assert_eq!(d.confirmed(), Some(Cp1251));
    assert_eq!(d.trusted(), None);
}

#[test]
fn persistent_ties_and_mixed_streams_do_not_earn_trust() {
    let mut d = Detector::default();
    unique(&mut d, Cp1250, "Šta radiš?", 0..220);
    assert_eq!(d.trusted(), None);
    let mut d = Detector::default();
    feed(&mut d, Cp1251, &RU, "ko");
    for i in 0..200 {
        unique(&mut d, Cp1251, RU[i % 6], i..i + 1);
        unique(&mut d, Utf8, KO[i % 6], i..i + 1);
        assert_eq!(d.trusted(), None);
    }
}
