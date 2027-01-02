use super::*;
use fasttext_pure_rs::FastText;
use std::{collections::VecDeque, sync::OnceLock};

fn sample(doc: &Document) -> Option<String> {
    let mut plain = String::new();
    for (kind, text) in doc.spans() {
        match kind {
            Kind::Color(_) => continue,
            Kind::Command if plain.trim().is_empty() => return None,
            Kind::Text => plain.push_str(text),
            _ => plain.push(' '),
        }
    }
    let mut result = String::new();
    for token in plain.split_whitespace() {
        if token.contains(['/', '@', ':', '\\']) || token.trim_matches('.').contains('.') {
            continue;
        }
        let word = token.trim_matches(|c: char| !c.is_alphabetic());
        if word.is_empty() {
            continue;
        }
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
        if result.len() >= 512 {
            break;
        }
    }
    let letters = result.chars().filter(|c| c.is_alphabetic()).count();
    (letters >= 12 && (result.contains(' ') || result.chars().any(|c| ('一'..='鿿').contains(&c))))
        .then_some(result)
}

fn classify(text: &str) -> Option<(&'static str, f32)> {
    static MODEL: OnceLock<Option<FastText>> = OnceLock::new();
    let model = MODEL
        .get_or_init(|| {
            FastText::load_from_reader(&include_bytes!("../../../assets/lid.176.ftz")[..]).ok()
        })
        .as_ref()?;
    let scores = model.predict(text, 2, 0.0).ok()?;
    let best = scores.first()?;
    let code = best.label.strip_prefix("__label__")?;
    let lang = MODES
        .iter()
        .filter_map(|m| m.0.split_once('-'))
        .find(|p| p.0 == code)?
        .0;
    let score = best.probability;
    (score >= 0.65 && score - scores.get(1).map_or(0., |p| p.probability) >= 0.4)
        .then_some((lang, score))
}

// Only distinct, meaningful originals may vote. Keep scores so that a few
// unambiguous sentences can outweigh uncertain connection notices.
#[derive(Default)]
pub struct Evidence(VecDeque<(String, &'static str, f32)>);
impl Evidence {
    pub fn observe(&mut self, doc: &Document) -> bool {
        let Some(text) = sample(doc) else {
            return false;
        };
        let key = text.to_lowercase();
        if self.0.iter().any(|(s, ..)| s == &key) {
            return false;
        }
        let Some((lang, score)) = classify(&text) else {
            return false;
        };
        if self.0.len() == 16 {
            self.0.pop_front();
        }
        self.0.push_back((key, lang, score));
        true
    }

    // A single qualifying original can start the session. Only winner() may
    // replace a saved choice or commit a language to the server profile.
    pub fn initial(&self) -> Option<&'static str> {
        self.0.front().map(|vote| vote.1)
    }

    pub fn winner(&self) -> Option<&'static str> {
        if self.0.len() < 3 {
            return None;
        }
        let strong = self.0.iter().filter(|v| v.2 >= 0.93).count();
        let dominant = self.0.iter().find(|v| {
            let count = self.0.iter().filter(|w| w.1 == v.1).count();
            count >= 5 && count * 4 >= self.0.len() * 3
        });
        if let Some(v) = dominant {
            return Some(v.1);
        }
        if strong < 3 {
            return None;
        }
        let lang = self
            .0
            .iter()
            .find(|v| {
                self.0.iter().filter(|w| w.1 == v.1 && w.2 >= 0.93).count() * 4 >= strong * 3
            })?
            .1;
        let mut joint = String::new();
        let mut count = 0;
        for (text, code, score) in &self.0 {
            if *code == lang {
                count += 1;
                if *score >= 0.93 {
                    joint.push_str(text);
                    joint.push(' ');
                }
            }
        }
        if count * 2 <= self.0.len() || joint.chars().filter(|c| c.is_alphabetic()).count() < 90 {
            return None;
        }
        classify(&joint)
            .filter(|&(code, score)| code == lang && score >= 0.93)
            .map(|p| p.0)
    }
}

// A completed translation can refresh an entire chat ring.
#[derive(Default)]
pub(super) struct Predictions(VecDeque<(String, Option<&'static str>)>);
impl Predictions {
    pub(super) fn message(&mut self, doc: &Document) -> Option<&'static str> {
        let text = sample(doc)?;
        if let Some((_, lang)) = self.0.iter().find(|p| p.0 == text) {
            return *lang;
        }
        let lang = classify(&text).filter(|p| p.1 >= 0.93).map(|p| p.0);
        if self.0.len() == 256 {
            self.0.pop_front();
        }
        self.0.push_back((text, lang));
        lang
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc(text: &str) -> Document {
        Document::new(text.as_bytes(), samp_text::Page::Utf8, &["PlayerName"]).unwrap()
    }
    #[test]
    fn mixed_languages_need_a_sustained_majority() {
        let mut votes = Evidence::default();
        let english = include_str!("../../../../../bench/unseen.tsv")
            .lines()
            .map(|line| line.split_once('\t').unwrap().1);
        for (line, other) in [
            "¿Dónde está la estación de tren más cercana?",
            "No puedo encontrar las llaves de mi coche",
            "Necesito ayuda para encontrar el hospital",
            "¿Cuánto cuesta el billete de autobús?",
            "Por favor espere hasta que llegue la policía",
            "¿Puedes llevarme al aeropuerto esta noche?",
        ]
        .into_iter()
        .zip(english.clone())
        {
            votes.observe(&doc(line));
            votes.observe(&doc(other));
        }
        assert_eq!(votes.winner(), None);
        assert!(votes.0.len() >= 6);
        for line in english {
            votes.observe(&doc(line));
        }
        assert_eq!(votes.winner(), Some("en"));
        assert!(votes.0.len() <= 16);
    }

    #[test]
    fn portuguese_and_spanish_votes_do_not_merge() {
        let mut votes = Evidence::default();
        for line in [
            "Você pode me ajudar a encontrar a estação de trem?",
            "Onde fica o hospital mais próximo da minha casa?",
            "Por favor aguarde a chegada do próximo ônibus",
            "Não consegui encontrar as chaves do meu carro",
            "Você já recebeu o pagamento pelo seu trabalho?",
            "O seu veículo está estacionado do outro lado da rua",
            "Não há mais lugares disponíveis no estacionamento",
            "¿Dónde está la estación de tren más cercana?",
        ] {
            votes.observe(&doc(line));
        }
        assert_eq!(votes.winner(), Some("pt"));
        assert!(votes.0.iter().any(|entry| entry.1 == "es"));
    }

    #[test]
    fn auto_language() {
        let mut votes = Evidence::default();
        for s in [
            "da",
            "ok",
            "no",
            "PlayerName 345 {AAFFFF}https://example.com",
            "/sms 12 Please meet me at the station",
        ] {
            assert_eq!(sample(&doc(s)), None);
        }
        let start = Instant::now();
        for i in 0..30 {
            votes.observe(&doc(&format!(
                "PlayerName {{ABCDEF}}Please choose your destination {i}"
            )));
        }
        println!("cold and duplicates {:?}", start.elapsed());
        assert_eq!(votes.0.len(), 1);
        for s in [
            "Please wait until the bus arrives",
            "Where can I buy a new car",
            "You have successfully created an account",
            "The police station is closed until tomorrow",
            "Can you pick me up at the station",
            "Please enter your password to log in",
        ] {
            votes.observe(&doc(s));
        }
        assert_eq!(votes.winner(), Some("en"));
        let mut p = Predictions::default();
        assert_eq!(
            p.message(&doc("¿Dónde está la estación de tren más cercana?")),
            Some("es")
        );
        assert_eq!(votes.winner(), Some("en"));
    }
}
