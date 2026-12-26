//! Only explicit script evidence can override the selected source.
//! A foreign message may use one additional installed CPU route, never initiate a download.
use crate::{service::Service, view::MODES};
use samp_text::{Document, Kind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn detect(doc: &Document) -> Option<&'static str> {
    // Match the document boundary used by the translation pipeline, including
    // cosmetic style changes and whitespace before the command.
    if doc
        .spans()
        .find(|(kind, text)| !matches!(kind, Kind::Color(_)) && !text.trim().is_empty())
        .is_some_and(|(_, text)| text.trim_start().starts_with('/'))
    {
        return None;
    }
    let mut letters = 0;
    let mut hangul = 0;
    let mut cyr = 0;
    let mut uk = false;
    let mut ru = false;
    for (kind, s) in doc.spans().filter(|(k, _)| *k == Kind::Text) {
        debug_assert_eq!(kind, Kind::Text);
        for c in s.chars().filter(|c| c.is_alphabetic()) {
            letters += 1;
            match c {
                '가'..='힣' => hangul += 1,
                'А'..='я' | 'Ё' | 'ё' | 'І' | 'і' | 'ї' | 'Ї' | 'Є' | 'є' | 'ґ' | 'Ґ' =>
                {
                    cyr += 1;
                    uk |= "ЇїЄєҐґІі".contains(c);
                    // The hard sign is common in Bulgarian as well.
                    ru |= "ЁёЫыЭэ".contains(c);
                }
                _ => {}
            }
        }
    }
    if letters >= 4 && letters == hangul {
        Some("ko")
    } else if letters >= 6 && letters == cyr && ru != uk {
        Some(if uk { "uk" } else { "ru" })
    } else {
        None
    }
}
const RETRY_DELAY: Duration = Duration::from_secs(30);

pub enum Route<'a> {
    Translate(&'a mut Service),
    Original,
    RetryAt(Instant),
}

#[derive(Default)]
pub struct Router {
    route: Option<&'static str>,
    service: Option<Service>,
    attempts: Vec<(&'static str, Instant)>,
    last: Option<Instant>,
    rev: u64,
}
impl Router {
    pub fn invalidate_paths(&mut self, mask: u8) {
        if let Some(service) = &mut self.service {
            service.invalidate_paths(mask);
        }
    }

    pub fn busy(&self) -> bool {
        self.service.as_ref().is_some_and(|s| s.busy())
    }

    pub fn poll(&mut self) -> u64 {
        if let Some(s) = self.service.as_mut() {
            let before = (s.ready, s.revision);
            if !s.poll()
                || self
                    .last
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
            {
                self.service = None;
                self.rev = self.rev.wrapping_add(1);
            } else if before != (s.ready, s.revision) {
                // A new worker starts its own sequence from zero. Keep the
                // presentation revision monotonic across route replacements.
                self.rev = self.rev.wrapping_add(1);
            }
        }
        self.rev
    }
    pub fn select<'a>(
        &'a mut self,
        root: &Path,
        mode: usize,
        doc: &Document,
        normal: Option<&'a mut Service>,
    ) -> Option<&'a mut Service> {
        match self.route_for(root, mode, doc, normal?) {
            Route::Translate(service) => Some(service),
            _ => None,
        }
    }
    pub fn route_for<'a>(
        &'a mut self,
        root: &Path,
        mode: usize,
        doc: &Document,
        normal: &'a mut Service,
    ) -> Route<'a> {
        let Some((src, dst)) = MODES[mode].0.split_once('-') else {
            return Route::Original;
        };
        let Some(lang) = detect(doc) else {
            return Route::Translate(normal);
        };
        // Russian and Ukrainian markers such as ы and і also occur in
        // Belarusian. Preserve the selected direction in that language pair.
        if (src == "be" || dst == "be") && matches!(lang, "ru" | "uk") {
            return Route::Translate(normal);
        }
        if lang == dst {
            return Route::Original;
        }
        if normal.remote.is_some() || lang == src {
            return Route::Translate(normal);
        }
        let Some(pair) = MODES
            .iter()
            .find(|r| r.0.split_once('-') == Some((lang, dst)))
            .map(|r| r.0)
        else {
            return Route::Original;
        };
        if self.route != Some(pair) || self.service.is_none() {
            let now = Instant::now();
            self.attempts
                .retain(|(_, t)| now.duration_since(*t) < RETRY_DELAY);
            // Replaying a chat snapshot must not churn workers. Let a blocked
            // subscriber retry at the same deadline as the route itself.
            if let Some(deadline) = self
                .attempts
                .iter()
                .filter(|(p, _)| *p == pair || (self.service.is_some() && Some(*p) == self.route))
                .map(|(_, start)| *start + RETRY_DELAY)
                .max()
            {
                return Route::RetryAt(deadline);
            }
            self.attempts.push((pair, now));
            self.route = Some(pair);
            self.service = Service::installed(root.into(), pair);
            if self.service.is_none() {
                return Route::RetryAt(now + RETRY_DELAY);
            }
        }
        self.last = Some(Instant::now());
        self.service
            .as_mut()
            .map_or(Route::Original, Route::Translate)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires embedded offline worker"]
    fn absent_pair_never_fetches() {
        let dir = std::env::temp_dir().join(format!(
            "samp-route-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut normal = Service::installed(dir.clone(), "en-ru").unwrap();
        let mode = MODES.iter().position(|m| m.0 == "en-ru").unwrap();
        let mut router = Router::default();
        for (text, route) in [("공항에서 만나요", "ko-ru"), ("Ми біля вокзалу", "uk-ru")]
        {
            let doc = Document::new(text.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            assert!(router.select(&dir, mode, &doc, Some(&mut normal)).is_some());
            assert_eq!(router.route, Some(route));
            let start = Instant::now();
            while router.service.is_some() {
                router.poll();
                assert!(start.elapsed().as_secs() < 10);
                std::thread::sleep(Duration::from_millis(10));
            }
            let expected = router.attempts.last().unwrap().1 + RETRY_DELAY;
            assert!(
                matches!(router.route_for(&dir, mode, &doc, &mut normal), Route::RetryAt(t) if t == expected)
            );
            let own =
                Document::new("Где ты сейчас?".as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            assert!(matches!(
                router.route_for(&dir, mode, &own, &mut normal),
                Route::Original
            ));
        }
        assert!(!dir.join("models").exists());
        let start = Instant::now();
        while normal.poll() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(normal);
        for f in std::fs::read_dir(&dir).unwrap() {
            let path = f.unwrap().path();
            assert_eq!(path.extension().unwrap(), "exe");
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn detector_cost_and_abstention() {
        let mut times = Vec::new();
        let mut total = 0;
        let mut abstained = 0;
        let mut applicable = 0;
        let mut wrong_skips = 0;
        let pairs = include_str!("../../../bench/rp.tsv")
            .lines()
            .chain(include_str!("../../../bench/unseen.tsv").lines())
            .flat_map(|row| {
                let (ru, en) = row.split_once('\t').unwrap();
                [("ru", ru), ("en", en)]
            });
        let extra = include_str!("../../../bench/language.tsv")
            .lines()
            .map(|row| row.split_once('\t').unwrap());
        for (expected, source) in pairs.chain(extra) {
            let doc = Document::new(source.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            for _ in 0..100 {
                let now = Instant::now();
                std::hint::black_box(detect(&doc));
                times.push(now.elapsed().as_nanos());
            }
            let guess = detect(&doc);
            // Count each direction once. A false own-language decision skips
            // translation, whereas an abstention still uses the server route.
            for target in ["ru", "uk", "ko", "en"] {
                if expected != target && expected != "-" {
                    applicable += 1;
                    wrong_skips += usize::from(guess == Some(target));
                }
            }
            assert!(
                guess.is_none_or(|lang| lang == expected),
                "{source}: {guess:?}"
            );
            abstained += usize::from(guess.is_none());
            total += 1;
        }
        assert_eq!(wrong_skips, 0);
        times.sort_unstable();
        println!(
            "detector {total} samples, {abstained} abstentions, wrong own-language skips {wrong_skips}/{applicable}, p50 {} ns, p95 {} ns",
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
    }

    #[test]
    fn supplied_boundaries_and_server_bytes() {
        use samp_text::Page;
        let source = "Example {FFAA00}공항에서 만나요";
        let doc = |names: &[&str]| Document::new(source.as_bytes(), Page::Utf8, names).unwrap();
        assert_eq!(detect(&doc(&[])), None);
        assert_eq!(detect(&doc(&["Example"])), Some("ko"));
        for (utf, cp) in [
            (
                include_bytes!("../../samp-text/tests/fixtures/bubble.utf8").as_slice(),
                include_bytes!("../../samp-text/tests/fixtures/bubble.cp1251").as_slice(),
            ),
            (
                include_bytes!("../../samp-text/tests/fixtures/chat.utf8").as_slice(),
                include_bytes!("../../samp-text/tests/fixtures/chat.cp1251").as_slice(),
            ),
        ] {
            let a = Document::new(utf, Page::Utf8, &[]).unwrap();
            let b = Document::new(cp, Page::Cp1251, &[]).unwrap();
            assert_eq!(a.text(), b.text());
            assert_eq!(detect(&a), None);
            assert_eq!(detect(&b), None);
        }
    }

    #[test]
    #[ignore = "requires installed offline ko-en, uk-en, en-ko and en-ru CPU models"]
    fn switching_languages_is_per_utterance() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut normal = Service::installed(root.clone(), "en-ru").unwrap();
        let mode = MODES.iter().position(|m| m.0 == "en-ru").unwrap();
        let mut router = Router::default();
        let ambiguous =
            Document::new("Мы тут чакаем".as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
        assert_eq!(detect(&ambiguous), Some("ru"));
        let be = MODES.iter().position(|m| m.0 == "be-ru").unwrap();
        assert!(matches!(
            router.route_for(&root, be, &ambiguous, &mut normal),
            Route::Translate(_)
        ));
        assert!(router.attempts.is_empty());
        for line in ["ок", "gg", "123", "👍", "Привіт ещё раз", "Hello 안녕하세요"] {
            let doc = Document::new(line.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            let Route::Translate(selected) = router.route_for(&root, mode, &doc, &mut normal)
            else {
                panic!("Ambiguous input did not use the server route: {line}");
            };
            assert!(std::ptr::eq(selected, &normal));
        }
        assert!(router.attempts.is_empty());
        for (source, expected, wait_for_slot) in [
            ("공항에서 만나요", Some("аэропорт"), false),
            ("Где ты сейчас?", None, false),
            ("Where is the airport?", Some("аэропорт"), false),
            ("공항에서 만나요", Some("аэропорт"), false),
            ("Де можна орендувати автомобіль?", Some("аренд"), true),
        ] {
            let doc = Document::new(source.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            if wait_for_slot {
                assert!(matches!(
                    router.route_for(&root, mode, &doc, &mut normal),
                    Route::RetryAt(_)
                ));
                for (_, start) in &mut router.attempts {
                    *start -= RETRY_DELAY;
                }
            }
            let start = Instant::now();
            let previous = router.rev;
            loop {
                assert!(normal.poll() && start.elapsed() < Duration::from_secs(30));
                assert!(router.poll() >= previous);
                let Some(worker) = router.select(&root, mode, &doc, Some(&mut normal)) else {
                    assert!(expected.is_none(), "{source}");
                    break;
                };
                worker.request(source);
                if let Some(result) = worker.cache.get(source) {
                    assert!(
                        result.to_lowercase().contains(expected.unwrap()),
                        "{source}: {result}"
                    );
                    println!("per-utterance {source} => {result} in {:?}", start.elapsed());
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(normal.revision, 1);
        assert_eq!(router.route, Some("uk-ru"));

        // The same server can have Korean readers. A skipped line must
        // not enqueue any request or change the outgoing direction.
        drop(router);
        drop(normal);
        let mode = MODES.iter().position(|m| m.0 == "en-ko").unwrap();
        let mut normal = Service::installed(root.clone(), "en-ko").unwrap();
        let mut router = Router::default();
        let start = Instant::now();
        while !normal.ready {
            assert!(normal.poll() && start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
        for text in ["공항에서 만나요", "Where is the airport?", "공항에서 만나요"] {
            let doc = Document::new(text.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
            match router.route_for(&root, mode, &doc, &mut normal) {
                Route::Original => assert_eq!(text, "공항에서 만나요"),
                Route::Translate(worker) => {
                    assert_eq!(text, "Where is the airport?");
                    worker.request(text);
                    while !worker.available() {
                        assert!(worker.poll() && start.elapsed() < Duration::from_secs(30));
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    assert!(worker.cache[text].chars().any(|c| ('가'..='힣').contains(&c)));
                }
                Route::RetryAt(_) => panic!("Unexpected language switch"),
            }
        }
        assert_eq!(normal.revision, 1);
        assert!(router.attempts.is_empty());
        assert_eq!(MODES[mode].1, "ko-en");
    }

    #[test]
    fn script_evidence() {
        for (s, want) in [
            ("[152] {FF0000}공항에서 만나요", Some("ko")),
            ("Где ты сейчас?", Some("ru")),
            ("Ми біля вокзалу", Some("uk")),
            ("ок", None),
            ("gg", None),
            ("Привет", None),
            ("152 🎉", None),
            ("Hello 안녕하세요", None),
            ("/pay 22", None),
            (" {00FF00} /sms 31 공항에서 만나요", None),
            ("{FF0000}/help Где ты сейчас?", None),
            ("Къде е гарата?", None),
            (" /sms 31 공항에서 만나요", None),
            ("{00FF00}Ти біля вокзалу?", Some("uk")),
            ("Привіт ещё раз", None),
            ("홍길동", None),
            ("Завтра на вокзале", None),
        ] {
            assert_eq!(
                detect(&Document::new(s.as_bytes(), samp_text::Page::Utf8, &[]).unwrap()),
                want,
                "{s}"
            );
        }
    }
}
