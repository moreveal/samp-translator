//! Evidence from original server bytes only. Renderer UTF-8 has no vote.
use crate::Page;
use std::collections::VecDeque;

const WINDOW: usize = 12;
const RECENT: usize = 128;
const TRUST_WINDOW: usize = 100;
const PUNCTUATION: &str = "«»…–—’“”„。！？、，：";
type Scores = [i16; Page::ALL.len()];

#[derive(Default)]
pub struct Detector {
    recent: VecDeque<Vec<u8>>,
    history: VecDeque<Scores>,
    confirmed: Option<Page>,
    trusted: bool,
    // At most four informative observations, retaining only suspect bytes.
    checks: VecDeque<Option<Vec<u8>>>,
}

pub fn fallback(language: &str) -> Page {
    use Page::*;
    match language {
        "ru" | "uk" | "be" | "bg" => Cp1251,
        "pl" | "sr" | "ro" | "cs" | "hr" | "hu" | "sk" => Cp1250,
        "ko" => Cp949,
        "zh" => Cp936,
        "ja" => Cp932,
        "th" => Cp874,
        "ar" => Cp1256,
        "he" => Cp1255,
        "el" => Cp1253,
        "tr" => Cp1254,
        "lt" | "lv" | "et" => Cp1257,
        "vi" => Cp1258,
        _ => Cp1252,
    }
}

impl Detector {
    /// Only pass a saved result from the extended confidence check.
    pub fn new(saved: Option<Page>) -> Self {
        Self {
            confirmed: saved,
            trusted: saved.is_some(),
            ..Self::default()
        }
    }

    pub fn active(&self, language: &str) -> Page {
        self.confirmed.unwrap_or_else(|| fallback(language))
    }

    pub fn confirmed(&self) -> Option<Page> {
        self.confirmed
    }

    pub fn trusted(&self) -> Option<Page> {
        self.confirmed.filter(|_| self.trusted)
    }

    /// A provisional Latin decoder can lag behind new evidence. Offer the
    /// server language's page only for a translation the primary cannot send.
    /// Never train the incoming detector on our own generated text.
    pub fn outgoing_alternative(&self, language: &str) -> Option<Page> {
        use Page::*;
        let current = self.confirmed?;
        let candidate = fallback(language);
        let latin = |p| matches!(p, Cp1250 | Cp1252 | Cp1254 | Cp1257 | Cp1258);
        if self.trusted || language.is_empty() || candidate == current || !latin(current) || !latin(candidate) {
            return None;
        }
        let mut support = 0;
        for row in self.history.iter().rev().take(4) {
            let score = row[candidate as usize];
            if row[current as usize] > score {
                return None;
            }
            support += usize::from(score >= 8 && score == *row.iter().max()?);
        }
        (support >= 3).then_some(candidate)
    }

    /// The caller supplies new native messages in arrival order, never redraws.
    pub fn observe(&mut self, bytes: &[u8], language: &str) {
        if bytes.is_ascii() || bytes.len() > 4096 {
            return;
        }
        // Ignore formatting, counters and timestamps in repeated announcements.
        let mut key = Vec::new();
        let mut rest = bytes;
        while let Some((&b, tail)) = rest.split_first() {
            if b == b'{'
                && tail.get(6) == Some(&b'}')
                && tail[..6].iter().all(u8::is_ascii_hexdigit)
            {
                rest = &tail[7..];
                continue;
            }
            if !b.is_ascii() || b.is_ascii_alphabetic() {
                key.push(b.to_ascii_lowercase());
            }
            rest = tail;
        }
        if key.len() < 3 || self.recent.contains(&key) {
            return;
        }
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(key);

        if let Some(page) = self.trusted() {
            let suspect = match page.decode(bytes) {
                Err(_) => true,
                Ok(text) => {
                    // A short name, a shared punctuation mark or a single
                    // valid UTF-8 accent is not evidence of corruption.
                    let q = quality(page, &text, bytes);
                    if q < 6 {
                        let non_ascii = text.chars().filter(|c| !c.is_ascii()).take(4).count();
                        if (page == Page::Utf8 && q == 4)
                            || (non_ascii < 4
                                && text.chars().filter(|c| c.is_alphabetic()).take(4).count() < 4)
                            || !text
                                .chars()
                                .any(|c| !c.is_ascii() && !PUNCTUATION.contains(c))
                        {
                            return;
                        }
                    }
                    q < 6
                }
            };
            if self.checks.len() == 4 {
                self.checks.pop_front();
            }
            self.checks.push_back(suspect.then(|| bytes.to_vec()));
            if self.checks.iter().flatten().count() < 3 {
                return;
            }
            // Keep the incumbent and normal switching hysteresis. Replay the
            // suspect observations once, without re-entering deduplication.
            self.trusted = false;
            for bad in std::mem::take(&mut self.checks).into_iter().flatten() {
                self.score(&bad, language);
            }
            return;
        }
        self.score(bytes, language);
    }

    fn score(&mut self, bytes: &[u8], language: &str) {
        let decoded = Page::ALL.map(|page| page.decode(bytes).ok());
        let mut scores = Page::ALL.map(|page| {
            decoded[page as usize]
                .as_deref()
                .map_or(0, |text| quality(page, text, bytes))
        });
        // Shared repertoires are common (e.g. Western European and Turkish).
        // Identical readings are observationally indistinguishable.
        for i in 0..scores.len() {
            if scores[i] == 0 {
                continue;
            }
            for j in 0..scores.len() {
                if scores[j] < scores[i] && decoded[i] == decoded[j] {
                    scores[j] = scores[i];
                }
            }
        }
        // Unreadable observations age the window without donating a vote
        // to the least implausible decoder.
        let plausible = scores.iter().any(|&s| s >= 6);
        if !plausible {
            scores.fill(0);
        }
        if self.history.len() == TRUST_WINDOW {
            self.history.pop_front();
        }
        self.history.push_back(scores);
        if plausible {
            self.consider(language);
        }
    }

    fn consider(&mut self, language: &str) {
        let mut totals: Scores = [0; Page::ALL.len()];
        for scores in self.history.iter().rev().take(WINDOW) {
            for (sum, &value) in totals.iter_mut().zip(scores) {
                *sum += value;
            }
        }
        // A small, non-accumulating prior cannot break an observational tie.
        totals[fallback(language) as usize] += 2;
        let mut ranked = Page::ALL;
        ranked.sort_unstable_by_key(|&page| -totals[page as usize]);
        let [best, next, ..] = ranked;
        if Some(best) == self.confirmed {
            if self.history.len() == TRUST_WINDOW
                && self
                    .history
                    .iter()
                    .rev()
                    .take(4)
                    .filter(|s| s[best as usize] >= 6)
                    .count()
                    >= 3
                && self.stable(best)
            {
                self.trusted = true;
                self.history.clear();
            }
            return;
        }
        let switching = self.confirmed.is_some();
        let required = if switching { 5 } else { 3 };
        let margin = if switching { 10 } else { 5 };
        let i = best as usize;
        if totals[i] - totals[next as usize] < margin || self.history.back().unwrap()[i] < 6 {
            return;
        }
        // Require independent evidence against every rival, including the
        // incumbent. A single exceptional line cannot settle a long tie.
        let recent = || self.history.iter().rev().take(required + 1);
        if recent()
            .filter(|s| s[i] >= 6 && s[i] == *s.iter().max().unwrap())
            .count()
            >= required
            && ranked[1..].iter().all(|&other| {
                recent()
                    .filter(|s| s[i] >= 6 && s[i] > s[other as usize])
                    .count()
                    >= required - 1
            })
        {
            self.confirmed = Some(best);
            if switching {
                self.history.clear();
            }
        }
    }

    // No language prior here. A tie, even on a long stream, is not a win.
    fn stable(&self, page: Page) -> bool {
        let i = page as usize;
        let mut leads = [0i16; Page::ALL.len()];
        let mut wins = [0; Page::ALL.len()];
        let mut strong = 0;
        for row in &self.history {
            let top = row[i] >= 6 && row.iter().all(|&s| s <= row[i]);
            strong += usize::from(top);
            for (j, &score) in row.iter().enumerate() {
                leads[j] += row[i] - score;
                wins[j] += usize::from(top && row[i] > score);
            }
        }
        strong >= 90 && (0..leads.len()).all(|j| i == j || leads[j] >= 200 && wins[j] >= 60)
    }
}

// Judge the non-ASCII part. ASCII padding cannot rescue invalid bytes.
fn quality(page: Page, text: &str, bytes: &[u8]) -> i16 {
    use Page::*;
    let mut extended = 0;
    let mut ascii = 0;
    let mut bad = 0;
    let mut marked = 0;
    let mut combining = 0;
    let mut capitals = 0;
    let mut vowels = 0;
    let mut common = 0;
    let mut mixed = 0;
    let mut previous: Option<char> = None;
    let mut repeated = 0;
    let mut longest = 0;
    for c in text.chars() {
        if c.is_control() && !matches!(c, '\r' | '\n' | '\t')
            || matches!(c, '\u{fffd}' | '\u{e000}'..='\u{f8ff}')
        {
            return 0;
        }
        repeated = if previous == Some(c) { repeated + 1 } else { 1 };
        if let Some(p) = previous
            && ((p.is_ascii_alphabetic() && !c.is_ascii() && c.is_alphabetic())
                || (c.is_ascii_alphabetic() && !p.is_ascii() && p.is_alphabetic()))
        {
            mixed += 1;
        }
        previous = Some(c);
        if c.is_ascii() {
            ascii += i32::from(c.is_ascii_alphabetic());
            continue;
        }
        longest = longest.max(repeated);
        if PUNCTUATION.contains(c) {
            continue;
        }
        extended += 1;
        combining += i32::from(matches!(c, '\u{300}'..='\u{36f}'));
        capitals += i32::from(c.is_uppercase());
        let lower = c.to_lowercase().next().unwrap();
        let frequent = match page {
            Cp1251 => "оеаинтсрвлкмдпу",
            Cp1253 => "αεοτινησρυκπλάέίόως",
            Cp1255 => "ויהלרתבאמשנכעדח",
            Cp1256 => "اليمونتربعهسفدكجحطأ",
            Cp874 => "านรอกเ่ทมยสวคดตงิีั้",
            _ => "",
        };
        common += i32::from(frequent.contains(lower));
        let good = match page {
            Utf8 => c.is_alphabetic() || matches!(c, '\u{300}'..='\u{36f}'),
            Cp1251 | Cp1253 => {
                vowels += i32::from("аеёиоуыэюяіїєαεηιουωάέήίόύώ".contains(lower));
                if page == Cp1251 {
                    matches!(lower, 'а'..='я') || "ёіїєґўјљњђћџ".contains(lower)
                } else {
                    matches!(lower, 'ά'..='ώ')
                }
            }
            Cp1255 => matches!(c, 'א'..='ת' | '\u{5b0}'..='\u{5c7}'),
            Cp1256 => matches!(c, '\u{621}'..='\u{65f}' | '\u{670}'..='\u{6d3}'),
            Cp874 => matches!(c, 'ก'..='ฺ' | 'เ'..='๎'),
            Cp949 => matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ'),
            Cp932 | Cp936 | Cp950 => {
                // Frequent Han characters discriminate meaningful text from
                // valid but unrelated DBCS pairs. Kana is specific to Japanese.
                common += i32::from(
                    (page == Cp932 && matches!(c, 'ぁ'..='ヿ')) ||
                    "的一是不了人在有我他这這个個们們中来來上大为為和国國地到以说說时時要就出会會可也你對对生能而子那得于於着著下自之年過过发發後后作里裡用道行所然家種种事成方多都好沒没天去小起些看前開开还還进進从從心本日現现分因只但想实實长長身把法高很如問问能给給点點車车站請请歡欢遊游戲戏服器務务新見见謝谢等門门".contains(c)
                );
                matches!(c, '一'..='鿿') || (page == Cp932 && matches!(c, 'ぁ'..='ヿ'))
            }
            _ => {
                let alphabet = match page {
                    Cp1250 => "ąćęłńóśźżčďěňřšťůžáéíýäöüőúűôĺŕđăîâşţ",
                    Cp1254 => "çğıöşüâîû",
                    Cp1257 => "ąčęėįšųūžāēģīķļņõäöü",
                    Cp1258 => "ăâđêôơưàáèéìíòóùúý\u{300}\u{301}\u{303}\u{309}\u{323}",
                    _ => "àáâãäåæçèéêëìíîïðñòóôõöøùúûüýÿœßþ¿¡",
                };
                marked += i32::from(alphabet.contains(lower));
                c.is_alphabetic() || alphabet.contains(lower)
            }
        };
        bad += i32::from(!good);
    }
    if extended == 0 || bad * 5 > extended || longest >= 4 && longest * 2 >= extended {
        return 0;
    }
    if page == Utf8 {
        return if extended >= 2 { 14 } else { 4 };
    }
    if mixed > 0 && !matches!(page, Cp1250 | Cp1252 | Cp1254 | Cp1257 | Cp1258) {
        return 0;
    }
    if capitals >= 2 && capitals * 4 > extended && capitals < extended {
        return 0;
    }
    match page {
        Cp1250 | Cp1252 | Cp1254 | Cp1257 | Cp1258 => {
            if ascii < 3 || (extended > ascii + 2 && combining == 0) || marked == 0 {
                return 0;
            }
            if marked * 4 < extended * 3 {
                return 3;
            }
            if marked < extended {
                return 5;
            }
            // Thorn and eth are meaningful together with Icelandic vowels.
            // In a different alphabet the same bytes often denote unrelated letters.
            if page == Cp1252 && text.contains(['Þ', 'þ', 'Ð', 'ð']) {
                let vowels = text.chars().any(|c| "ÆæÖöÁáÉéÍíÓóÚúÝý".contains(c));
                let incompatible = text.chars().any(|c| {
                    !c.is_ascii() && c.is_alphabetic() && !"ÆæÖöÁáÉéÍíÓóÚúÝýÐðÞþ".contains(c)
                });
                return if incompatible || !vowels {
                    3
                } else if text.contains(['æ', 'Æ']) {
                    13
                } else {
                    8
                };
            }
            let distinctive = match page {
                Cp1250 => "čćžšđłśźżřěťňů",
                Cp1254 => "şğı",
                Cp1257 => "ėįųūāēģīķļņ",
                Cp1258 => "ơưđă\u{300}\u{301}\u{303}\u{309}\u{323}",
                // Western á/í and opening punctuation must compete equally
                // with Baltic į/ķ and Central European ż at the same bytes.
                _ => "àáèíùãõœñþð¿¡",
            };
            8 + 3 * i16::from(
                text.chars()
                    .any(|c| distinctive.contains(c.to_lowercase().next().unwrap())),
            )
        }
        Cp949 => {
            // The common KS X 1001 Hangul block is a stronger signal than
            // arbitrary UHC extension pairs (also frequent in Shift JIS).
            let mut raw = bytes.iter().copied();
            while let Some(lead) = raw.next() {
                if lead >= 128
                    && let Some(trail) = raw.next()
                {
                    common +=
                        i32::from((0xb0..=0xc8).contains(&lead) && (0xa1..=0xfe).contains(&trail));
                }
            }
            if extended < 3 || common * 4 < extended * 3 {
                return 0;
            }
            5 + (common * 6 / extended) as i16
        }
        Cp932 | Cp936 | Cp950 => {
            if extended < 3 || common * 5 < extended {
                return 0;
            }
            8 + (common * 4 / extended) as i16
        }
        _ => {
            if extended < 4 {
                return 0;
            }
            if matches!(page, Cp1251 | Cp1253)
                && (vowels * 6 < extended || vowels * 3 > extended * 2)
            {
                return 0;
            }
            if common * 3 < extended {
                return 0;
            }
            4 + ((common * 8 - bad * 10) / extended) as i16
        }
    }
}
