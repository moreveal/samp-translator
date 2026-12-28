use super::*;
use crate::pipeline::{self, Answer, Engine, Output};
use samp_text::{
    Page,
    conversation::{History, Identity},
};
struct Fake(&'static str, &'static str, &'static str);
impl Engine for Fake {
    fn languages(&self) -> (&str, &str) {
        (self.0, self.1)
    }
    fn query(&mut self, _: &str, _: bool) -> Answer<'_> {
        Answer::Final(self.2)
    }
}
fn doc(s: &str) -> Document {
    Document::new(s.as_bytes(), Page::Utf8, &[]).unwrap()
}
fn phrase(s: &str) -> Part {
    Part {
        kind: Kind::Text,
        color: None,
        text: s.into(),
    }
}
fn edit(pair: (&str, &str), s: &str, t: &str) -> String {
    let mut parts = [phrase(t)];
    apply(pair, &doc(s), &mut parts);
    parts[0].text.clone()
}
const RU: (&str, &str) = ("ru", "en");
const EN: (&str, &str) = ("en", "ru");

#[test]
fn finalization_is_directional_and_provider_independent() {
    let d = doc("куплю аксы??");
    for (source, live) in [(1, false), (2, false), (64, true), (0, true)] {
        let mut translator = Fake("ru", "en", "Buying axes.");
        assert_eq!(
            pipeline::render(&d, &mut translator, source, live)
                .tagged(0)
                .as_deref(),
            Some("buying accessories??")
        );
        assert_eq!(translator.2, "Buying axes.");
    }
    for pair in [("", ""), ("uk", "en"), ("ru", "fr"), EN] {
        assert_eq!(edit(pair, "куплю аксы", "buy axes"), "buy axes");
    }
    let mut e = Fake("en", "ru", "Где купить кожу?");
    assert_eq!(
        pipeline::render(&doc("Where can I buy a skin?"), &mut e, 1, false)
            .tagged(0)
            .as_deref(),
        Some("Где купить скин?")
    );
    let mut history = History::default();
    let body = "куплю аксы";
    let turn = history.begin(
        std::time::Instant::now(),
        Some(Identity {
            speaker: 1,
            channel: 2,
            generation: 1,
        }),
        body,
        true,
    );
    let mut engine = Fake("ru", "en", "Buying axes.");
    assert_eq!(
        pipeline::incoming(&doc(body), &mut engine, &turn)
            .tagged(0)
            .as_deref(),
        Some("buying accessories")
    );
    assert!(
        matches!(Output::Preview("Buying axes".into()).finish(&d,&engine),Output::Preview(s) if s=="Buying axes")
    );
    assert!(matches!(Output::Failed.finish(&d, &engine), Output::Failed));
    assert!(matches!(
        Output::Pending.finish(&d, &engine),
        Output::Pending
    ));
}

#[test]
fn preserve_structure_and_reordered_numbers() {
    let d = doc("продам аксы за 730");
    let mut parts = [
        Part {
            kind: Kind::Number,
            color: Some(0xff00),
            text: "730".into(),
        },
        phrase(" for "),
        Part {
            kind: Kind::Text,
            color: Some(5),
            text: "axes".into(),
        },
    ];
    apply(RU, &d, &mut parts);
    assert_eq!(parts[0].text, "730");
    assert_eq!(parts[0].color, Some(0xff00));
    assert_eq!(parts[2].text, "accessories");
    assert_eq!(parts[2].color, Some(5));
    let mut split = [phrase("buy ax"), phrase("es")];
    apply(RU, &doc("куплю аксы"), &mut split);
    assert_eq!(split[0].text, "buy ax");
    assert_eq!(split[1].text, "es");
    let mut named = [
        phrase("buy "),
        Part {
            kind: Kind::Name,
            color: None,
            text: "Axes".into(),
        },
    ];
    apply(RU, &doc("куплю аксы"), &mut named);
    assert_eq!(named[1].text, "Axes");
    let cp = Page::Cp1251;
    let raw = cp.encode_chat("куплю аксы", 128).unwrap();
    let d = Document::new(&raw, cp, &[]).unwrap();
    let mut parts = [phrase("buy axes")];
    apply(RU, &d, &mut parts);
    assert_eq!(parts[0].text, "buy accessories");
    assert_eq!(d.raw(), raw);
}

#[test]
fn multiple_disjoint_classes_and_intent() {
    for (s, t, a) in [
        (
            "сдам охру на неделю к зп",
            "I will give ochre for a week to zp",
            "I will rent out bodyguard for a week to salary",
        ),
        ("введите команду", "enter the team", "enter the command"),
        (
            "капитан команды",
            "captain of the command",
            "captain of the team",
        ),
        (
            "заглушил игрока на минуту",
            "drowned out the player for a minute",
            "muted the player for a minute",
        ),
        (
            "нужна мед карта",
            "need a honey card",
            "need a medical card",
        ),
        (
            "не продам аксы",
            "will not sell axes",
            "will not sell accessories",
        ),
    ] {
        assert_eq!(edit(RU, s, t), a, "{s}");
        assert_eq!(edit(RU, s, a), a);
    }
}

#[test]
fn ambiguous_or_protected_evidence_abstains() {
    for (s, t) in [
        ("сдам экзамен через час", "I will pass the exam in an hour"),
        ("куплю аксы и топор", "buy accessories and axes"),
        ("слово аксы", "word axes"),
        ("куплю аксы", "buy /axes"),
        ("куплю аксы", "buy Axe_Smith"),
        ("куплю аксы", "buy axes.net"),
        ("куплю аксы", "buy axes axes"),
        ("куплю аксы", "buy 'axes'"),
        ("куплю аксы за 700", "buy axes for 70"),
        ("куплю аксы", "buy axes\nnow"),
        ("куплю аксы", "buy axes https://example.net"),
        ("продам охру художнику за зп", "sell ochre for salary"),
        ("мёд и мед карта", "honey and a medical card"),
        ("мы работаем одной командой", "we work as one team"),
        ("введи команду в курс дела", "bring the team up to speed"),
        ("введите имя команды", "enter team name"),
        ("админ поможет", "admin will help"),
    ] {
        assert_eq!(edit(RU, s, t), t, "{s}")
    }
}
#[test]
fn reverse_uses_inflection_and_domain_evidence() {
    for (s, t, a) in [
        ("waiting at spawn", "жду на нересте", "жду на спавне"),
        ("walk to spawn", "иди к нересту", "иди к спавну"),
        (
            "buy skin shards",
            "купить осколки кожи",
            "купить осколки скина",
        ),
        (
            "sell at the market stall",
            "продать в стойле",
            "продать в киоске",
        ),
        (
            "got a mute for that",
            "получил немой за это",
            "получил мут за это",
        ),
    ] {
        assert_eq!(edit(EN, s, t), a, "{s}")
    }
    for (s, t) in [
        ("fish at spawn", "рыба на нересте"),
        ("rent a horse stall", "снять стойло для лошади"),
        ("buy skin cream", "купить крем для кожи"),
        ("sell a skin", "продам новую кожу"),
        ("the mute button", "немой режим"),
        ("report daily to admins", "ежедневный отчет"),
        ("buy a skin", "куплю скин"),
        ("sell animal skin", "продам кожу животного"),
    ] {
        assert_eq!(edit(EN, s, t), t, "{s}")
    }
}
