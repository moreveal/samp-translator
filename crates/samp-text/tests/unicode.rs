use samp_text::{Document, Error, Kind::*, Page::*, graphemes, previews};

const SKILLS: &[u8] = include_bytes!("fixtures/skills.cp1251");
const MARKET: &[u8] = include_bytes!("fixtures/market.cp1251");
const BUBBLE: &[u8] = include_bytes!("fixtures/bubble.cp1251");
const CHAT: &[u8] = include_bytes!("fixtures/chat.cp1251");

#[test]
fn pears_preserves_all_bytes_and_fields() {
    for raw in [SKILLS, MARKET, BUBBLE, CHAT] {
        let d = Document::new(raw, Cp1251, &["Kim_01"]).unwrap();
        assert_eq!(d.raw(), raw);
        assert_eq!(d.spans().map(|(_, v)| v).collect::<String>(), d.text());
        let (encoded, _, loss) = encoding_rs::WINDOWS_1251.encode(d.text());
        assert!(!loss);
        assert_eq!(encoded, raw);
    }
    let table = Document::new(SKILLS, Cp1251, &[]).unwrap();
    assert!(
        table
            .text()
            .starts_with("Навык \t Уровень [Очки] \t Звание")
    );
    assert_eq!(table.columns(), [3, 3, 1, 3, 1, 3, 1, 4, 1]);
    assert_eq!(
        table.spans().filter(|(k, _)| matches!(k, Color(_))).count(),
        8
    );
    assert_eq!(table.spans().filter(|(k, _)| *k == Number).count(), 8);
}

#[test]
fn pears_protected_values() {
    for (raw, expected) in [
        (
            CHAT,
            vec![
                (Color(0xffffff), "{ffffff}"),
                (Number, "2"),
                (Color(0xffcc66), "{ffcc66}"),
                (Literal, "["),
                (Command, "/stats"),
                (Literal, "]"),
            ],
        ),
        (
            MARKET,
            vec![
                (Color(0xcccccc), "{cccccc}"),
                (Command, "/shop"),
                (Color(0x99ff66), "{99ff66}"),
                (Literal, "["),
                (Number, "500$"),
                (Literal, "]"),
            ],
        ),
        (
            BUBBLE,
            vec![
                (Color(0x0066ff), "{0066ff}"),
                (Color(0xc2a2da), "{C2A2DA}"),
                (Name, "Kim_01"),
            ],
        ),
    ] {
        let d = Document::new(raw, Cp1251, &["Kim", "Kim_01"]).unwrap();
        assert_eq!(
            d.spans().filter(|(k, _)| *k != Text).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn switch_without_reconnecting() {
    let mut d = Document::new(MARKET, Cp1252, &[]).unwrap();
    assert!(!d.text().contains("Арендовать"));
    d.change_page(Cp1251, &[]).unwrap();
    assert!(d.text().contains("Арендовать"));
    assert_eq!(d.change_page(Utf8, &[]), Err(Error::InvalidBytes));
    assert_eq!(d.page(), Cp1251);
    assert_eq!(d.raw(), MARKET);
    assert!(d.text().contains("Арендовать"));
    assert_eq!(previews(b"ASCII 123").len(), 1);
    assert!(previews(MARKET).len() > 1);
}

#[test]
fn korean_and_outgoing_limits() {
    let ko = "안녕하세요";
    let bytes = [0xbe, 0xc8, 0xb3, 0xe7, 0xc7, 0xcf, 0xbc, 0xbc, 0xbf, 0xe4];
    assert_eq!(Cp949.decode(&bytes).unwrap(), ko);
    assert_eq!(Cp949.encode_chat(ko, 10).unwrap(), bytes);
    assert_eq!(Cp949.encode_chat(ko, 9), Err(Error::TooLong));
    assert_eq!(Cp949.decode(&bytes[..9]), Err(Error::InvalidBytes));
    assert_eq!(Cp1251.encode_chat(ko, 144), Err(Error::Unrepresentable));
    assert_eq!(Utf8.encode_chat(" /pay 3", 144), Err(Error::Command));
    assert_eq!(Utf8.encode_chat("a\0b", 144), Err(Error::Control));
    assert_eq!(
        Utf8.decode("Привет 안녕".as_bytes()).unwrap(),
        "Привет 안녕"
    );
    for n in 71..=73 {
        let t = format!("{}한👩‍💻е\u{301}", "a".repeat(n));
        assert_eq!(
            graphemes(&t).skip(n).map(|r| &t[r]).collect::<Vec<_>>(),
            ["한", "👩‍💻", "е\u{301}"]
        );
    }
}

#[test]
fn generated_roundtrips() {
    let parts = [
        "{abC123}",
        "\t",
        "\r\n",
        "\n",
        "{bad}",
        "안녕",
        "Kim_01",
        "/shop",
        "-12.5%",
        "{한글}",
        "\0",
        "[500$]",
        "я",
        "…",
        "한",
        "😀",
    ];
    let mut state = 42u32;
    for _ in 0..100_000 {
        let mut s = String::new();
        for _ in 0..10 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            s.push_str(parts[(state >> 28) as usize]);
        }
        let d = Document::new(s.as_bytes(), Utf8, &["Kim_01"]).unwrap();
        assert_eq!(d.spans().map(|(_, s)| s).collect::<String>(), s);
        assert_eq!(
            d.columns(),
            s.split('\n')
                .map(|r| r.split('\t').count())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            d.spans().filter(|(k, _)| matches!(k, Color(_))).count(),
            s.matches("{abC123}").count()
        );
    }
}

#[test]
fn git_and_checkout_agree() {
    for (cp, utf) in [
        (SKILLS, include_str!("fixtures/skills.utf8")),
        (MARKET, include_str!("fixtures/market.utf8")),
        (CHAT, include_str!("fixtures/chat.utf8")),
        (BUBBLE, include_str!("fixtures/bubble.utf8")),
    ] {
        let a = Document::new(cp, Cp1251, &["Kim_01"]).unwrap();
        let b = Document::new(utf.as_bytes(), Utf8, &["Kim_01"]).unwrap();
        assert_eq!(a.text(), utf);
        assert!(a.spans().eq(b.spans()));
    }
}

#[test]
fn formatted_values_preserve_exact_digits_and_field_boundaries() {
    for number in ["−€1\u{202f}203,04", "+500₽", "01:07:22", "٠١٢٫٥٪", "１２３", "9'500", "7.0%"] {
        let raw = format!("{number}.\tValue");
        let doc = Document::new(raw.as_bytes(), Utf8, &[]).unwrap();
        assert_eq!(doc.spans().collect::<Vec<_>>(),
            [(Number, number), (Text, "."), (Tab, "\t"), (Text, "Value")]);
    }
}
