//! A small bilingual span classifier for completed translations. Decoder text,
//! alignment and caches stay intact. The only writable ranges are inside a
//! single text run, after alignment and before authoring style is projected.
//! See docs/CONTEXT.md for the model format and held-out evaluation.
use super::Part;
use samp_text::{Document, Kind};
use serde::Deserialize;
use std::{collections::BTreeMap, ops::Range, sync::OnceLock};

type Scores = BTreeMap<String, Vec<(usize, i16)>>;

#[derive(Deserialize)]
struct Model {
    classes: Vec<String>,
    source: Scores,
    target: Scores,
    intent: BTreeMap<String, i16>,
}

fn model() -> Option<&'static Model> {
    static MODEL: OnceLock<Option<Model>> = OnceLock::new();
    MODEL
        .get_or_init(|| serde_json::from_str(include_str!("context.json")).ok())
        .as_ref()
}

struct Word {
    lower: String,
    run: usize,
    bytes: Range<usize>,
}
struct Line<'a> {
    runs: Vec<&'a str>,
    words: Vec<Word>,
    markers: Vec<&'a str>,
}
impl<'a> Line<'a> {
    fn read(parts: impl Iterator<Item = (Kind, &'a str)>, limit: usize) -> Option<Self> {
        let mut line = Self {
            runs: vec![],
            words: vec![],
            markers: vec![],
        };
        let mut remaining = limit;
        for (run, (kind, text)) in parts.enumerate() {
            if run >= 96 {
                return None;
            }
            remaining = remaining.checked_sub(text.chars().count())?;
            line.runs.push(text);
            match kind {
                Kind::Color(_) => continue,
                Kind::Number | Kind::Command | Kind::Name | Kind::Literal | Kind::Echo => {
                    line.markers.push(text);
                    continue;
                }
                Kind::Text => {}
                _ => return None,
            }
            if text.contains(['"', '«', '»', '“', '”', '@', '\\', '\n', '\r', '\t', '\x60'])
                || text.contains("://")
                || text.contains("www.")
            {
                return None;
            }
            let mut start = None;
            for (end, c) in text.char_indices().chain([(text.len(), ' ')]) {
                if c.is_alphanumeric() || c == '_' {
                    start.get_or_insert(end);
                } else if let Some(i) = start.take() {
                    let token = &text[i..end];
                    if token.contains('_')
                        || token.chars().any(char::is_numeric)
                        || text[..i].ends_with(['/', '#'])
                    {
                        line.markers.push(token);
                    }
                    line.words.push(Word {
                        lower: token.to_lowercase().replace('ё', "е"),
                        run,
                        bytes: i..end,
                    });
                }
            }
        }
        line.markers.sort_unstable();
        Some(line)
    }
    fn word(&self, i: usize) -> &str {
        self.words.get(i).map_or("", |w| w.lower.as_str())
    }
    fn has(&self, choices: &str) -> bool {
        choices
            .split_ascii_whitespace()
            .any(|key| self.words.iter().any(|w| w.lower == key))
    }
    fn stems(&self, choices: &str) -> bool {
        choices
            .split_ascii_whitespace()
            .any(|key| self.words.iter().any(|w| w.lower.starts_with(key)))
    }
    fn literal(&self) -> bool {
        self.has(
            "ник фамилия прозвище логин слово надпись кавычках кличка цитата дословно \
                    буквально переменная аббревиатура пароль написано псевдоним nickname username \
                    literal literally spelling password filename variable abbreviation quote word",
        )
    }
    fn unique(&self, key: &str) -> bool {
        self.words.iter().filter(|w| w.lower == key).count() == 1
    }
    fn standalone(&self, i: usize, j: usize) -> bool {
        let a = &self.words[i];
        let b = &self.words[j];
        let t = self.runs[a.run];
        let before = &t[..a.bytes.start];
        let after = &t[b.bytes.end..];
        !before.ends_with(['/', '#', '.', '\'', '’', '-', '[', '('])
            && !after.starts_with(['/', '\'', '’', '-', ']', ')', ':'])
            && !after
                .strip_prefix('.')
                .is_some_and(|s| s.starts_with(char::is_alphanumeric))
            && (!before.is_empty()
                || !self.runs[..a.run]
                    .iter()
                    .rev()
                    .find(|r| !r.is_empty())
                    .is_some_and(|s| s.ends_with(char::is_alphanumeric)))
            && (!after.is_empty()
                || !self.runs[b.run + 1..]
                    .iter()
                    .find(|r| !r.is_empty())
                    .is_some_and(|s| s.starts_with(char::is_alphanumeric)))
    }
}

struct Change {
    run: usize,
    range: Range<usize>,
    value: String,
}

fn change(t: &Line, i: usize, j: usize, label: &str) -> Option<Change> {
    let w = &t.words[i];
    let last = &t.words[j];
    if w.run != last.run || !t.standalone(i, j) {
        return None;
    }
    let range = w.bytes.start..last.bytes.end;
    let text = t.runs[w.run];
    let original = &text[range.clone()];
    let upper = original
        .chars()
        .all(|c| !c.is_alphabetic() || c.is_uppercase());
    if !upper && original.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    let mut value = label.to_owned();
    if upper && text.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) {
        value = value.to_uppercase();
    } else if original.starts_with(char::is_uppercase)
        && (text[..range.start].trim().is_empty()
            || text[..range.start]
                .trim_end()
                .ends_with([':', '!', '?', '.']))
    {
        let first = value.chars().next()?;
        value.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
    }
    Some(Change {
        run: w.run,
        range,
        value,
    })
}

// Gate homographs on positive evidence. An absent or contradictory cue
// vetoes the class even if both lexical scores are high.
fn supported(s: &Line, t: &Line, i: usize, j: usize, y: &str) -> bool {
    let prev = t.word(i.wrapping_sub(1));
    let next = t.word(j + 1);
    let at = |stem: &str| s.words.iter().position(|w| w.lower == stem).unwrap_or(0);
    let before = |stem: &str| s.word(at(stem).wrapping_sub(1));
    if matches!(prev, "a" | "an") && (prev == "an") != y.starts_with(['a', 'e', 'i', 'o', 'u']) {
        return false;
    }
    match y {
        "accessory" | "accessories" => {
            !t.stems("accessor")
                && s.stems(
                    "купл покуп прод скуп аренд сда цен лавк обмен меняю вшит сет крафт донат \
                    перенос слот прокач скин нашив инвентар торг",
                )
                && !s.stems(
                    "топор дров рубить лесоруб координат оси ось оружие секир колун деревь лезви",
                )
        }
        "salary" | "faction pay" => {
            s.stems(
                "зарплат деньг начисл бонус оплат повыш доход получ работ платят оклад скин сет \
                    кач охр фрак орг выплат надбав преми заработ прибав акс",
            ) && !s.stems(
                "ехать едь еду езжа возле рядом напротив встрет отвез локаци координат заед \
                    район вход телепорт парк цвет костюм надел дроб",
            )
        }
        "bodyguard" => {
            s.stems("зп зарплат крафт заработ добыч ремонт фрак орге шахт")
                && !s.stems("худож картин рисов пигмент краск желт кист цвет холст глин палитр")
        }
        "rent out" => matches!(prev, "will" | "ll")
            && !matches!(next, "up" | "away" | "back" | "out")
            && s.stems("аренд недел сутки месяц день час сет охру акс скин квартир машин")
            && !s.stems(
                "экзамен квест ломбар отдам продам переда подар возьму сниму верну полици зачет \
                    анализ тест",
            )
            && !s.has("не дам")
            && !t.stems("rent lease"),
        "muted" => {
            s.has("игрока")
                && s.stems("причин минут админ")
                && !s.stems("музык радио звук голос мотор")
                && matches!(next, "the" | "player")
        }
        "admin jail" | "in admin jail" => {
            s.stems("минут причин посадил наказа") && !s.stems("запись презентац") && !t.has("jail")
        }
        "medical" => {
            matches!(
                next,
                "insurance" | "card" | "exam" | "record" | "certificate" | "license"
            ) && !s.stems("пчел пасек слад медов банка улья прополис")
                && !s.runs.iter().any(|r| r.to_lowercase().contains("мёд"))
        }
        "mute" | "warning" => {
            s.stems(
                "причин минут забан наказа админ кикнул выдал репорт жалоб бан оскорб снял дали \
                    дай дам чат получи заглуш",
            ) || s.has("один второй два")
                || s.has("за")
        }
        "cooldown" => {
            (s.stems(
                "секунд минут часов жду остал сколько скок тайм сним сбро законч пройдет врем",
            ) || s.has("мин сек час"))
                && !s.stems("диск статистик убийств музык смерт")
        }
        "Discord" | "on Discord" | "Telegram" => s.stems(
            "напиш скинь пиш чат чек говор кину зайд ссыл звон отправ обща добав кинь связ \
                    сообщ голос отпиш",
        ),
        "faction" => {
            !s.stems("дроб числит знаменат матем") && s.stems("склад вступ ранг зарплат организац")
        }
        "family" => !s.stems("фамили слав") && s.has("в из у"),
        "please" | "thanks" => {
            !matches!(
                prev,
                "a" | "an"
                    | "the"
                    | "of"
                    | "for"
                    | "on"
                    | "to"
                    | "my"
                    | "his"
                    | "your"
                    | "her"
                    | "in"
            ) && !t.has("please thanks thank")
        }
        "скин" | "скина" | "скине" => {
            let source = s.stems(
                "buy sell rent character equip player upgrade patch shard wear price trade \
                    sprint cost swap gift unlock change server inventory shop stall market donate \
                    level dismantle",
            ) || s.has("much sj bp");
            let agreement_risk = [
                "ая", "яя", "ья", "ую", "юю", "ей", "ой", "ые", "ое", "ого", "ия",
            ]
            .iter()
            .any(|x| prev.ends_with(x));
            source
                && !agreement_risk
                && !next.ends_with("ась")
                && !next.ends_with("ала")
                && !next.ends_with("ая")
                && !s.stems(
                    "animal human face cream color colour leather snake bear burn tattoo hurt pale \
                    dry tan flesh itch blood dark black white smooth hair red pig deer",
                )
                && !s.has("skins my his her your on")
                && !t.stems("скин")
                && !s.stems("wound health care hospital sun beauty cosmetic")
                && !matches!(
                    prev,
                    "эта" | "эту" | "моя" | "ваша" | "вся" | "она" | "две" | "три" | "четыре"
                )
        }
        "спавн" | "спавна" | "спавне" | "спавну" => s
            .has("at to from near on point base our my your")
            && !s.stems(
                "fish trout salmon frog river egg breed pond lake ocean water crab sea carp cod",
            )
            && !t.stems("спавн")
            && (y != "спавн" || prev == "на" || prev == "это" || prev.is_empty()),
        "киоск" | "киоске" => {
            !s.stems(
                "horse stable cow barn animal pig cattle livestock engine toilet restroom \
                    bathroom shower car garage plane motor",
            ) && (s.stems(
                "sell buy market shop rent price trade item merch check vendor chest sale auction",
            ) || s.word(at("stall") + 1).starts_with(char::is_numeric)
                || s.runs[s.words[at("stall")].run][s.words[at("stall")].bytes.end..]
                    .trim()
                    .is_empty()
                    && s.runs
                        .get(s.words[at("stall")].run + 1)
                        .is_some_and(|r| r.starts_with(char::is_numeric)))
                && !t.stems("киоск лавк")
                && !prev.ends_with("ое")
                && !matches!(prev, "это" | "мое" | "его" | "одно" | "свое")
        }
        "мут" => {
            matches!(before("mute"), "a" | "the")
                && !s.stems(
                    "button audio microphon mic sound volume musician deaf person speak silent",
                )
                && !next.ends_with("ый")
                && !t.has("мут")
                && (next.is_empty()
                    || matches!(
                        next,
                        "за" | "на"
                            | "и"
                            | "или"
                            | "от"
                            | "в"
                            | "мне"
                            | "уже"
                            | "для"
                            | "после"
                            | "опять"
                    ))
        }
        "репорт" | "репорты" => s
            .stems("admin moderator cheat server player support hacker")
            && !s.stems(
                "police crime news form work daily file tax paper annual bank medical financial",
            )
            && !t.stems("репорт"),
        _ => true,
    }
}

// Score the ambiguous Russian noun using case and nearby stem features.
// Retain at most eight words on either side and three positional features.
// Human groups, ownership and technical syntax can veto even a high score.
fn intent(m: &Model, s: &Line, t: &Line, pos: usize) -> Option<Change> {
    let mut candidates = t
        .words
        .iter()
        .enumerate()
        .filter(|(_, w)| matches!(w.lower.as_str(), "team" | "teams" | "command" | "commands"));
    let (i, word) = candidates.next()?;
    if candidates.next().is_some() || s.has("team teams command commands") {
        return None;
    }
    let ru = s.word(pos);
    let left = s.word(pos.wrapping_sub(1));
    let right = s.word(pos + 1);
    let human = s.stems("коллектив участник капитан вратар соперни партнер товарищ член противни гонщик \
                    футбол побед выиг проиг турнир состязан разработчик вражеск матч тренер трениров \
                    соревнован чемпион напарник кубок вступлени волонтер фанат сборная лидер финал \
                    персонал коллег горд сформир сотрудник бригад друзья вместе дружно клуб состав \
                    зрител")
            || s.has("наша нашей вашу ваша всей мы они нас них смена смены")
            || t.stems("coach roster squad tournament championship captain hero member rival sports \
                    together staff colleague");
    let typed = s.stems(
        "ввод введ ввес ввел ввож вбей пропиш пропис забинд напечат вбить вбил впиш впис юзну",
    );
    let syntax = s.stems(
        "синтакс параметр аргумент консол слеш слэш бинд макрос раскладк алиас пробел \
                    некоррект неизвестн несуществ неверн недопуст формат",
    );
    let system = s.stems(
        "недоступ отключен заблокир сработа срабатыва распознана активиру автозаполн \
                    подсказк",
    ) || (s.has("доступна") && s.has("только"))
        || (left == "работает" && s.has("не"))
        || (right == "не" && s.stems("найден существ работа выполня распозн"));
    let usage = matches!(left, "через" | "помощью" | "посредством")
        || s.stems("использ восполь юзать выполня выполни");
    let slash = s.runs[s.words[pos].run][s.words[pos].bytes.end..]
        .trim_start_matches([' ', ':', '-'])
        .starts_with('/')
        || s.markers.iter().any(|a| a.starts_with('/'));
    let attribute = matches!(
        left,
        "капитан"
            | "эмблема"
            | "лидер"
            | "участники"
            | "состав"
            | "логотип"
            | "тренер"
            | "вратарь"
            | "флаг"
            | "игроки"
            | "чат"
            | "профиль"
    );
    let joining = matches!(left, "в" | "к" | "из" | "за" | "против")
        && s.stems("вступ присоед приглас игрок переход принят покин игра");
    let mut score = 0i32;
    let mut add =
        |feature: &str| score += i32::from(m.intent.get(feature).copied().unwrap_or_default());
    add("bias");
    add(&format!("case={ru}"));
    for (flag, k) in [
        (typed, "verb"),
        (syntax, "syntax"),
        (system, "system"),
        (usage, "through"),
        (human, "group"),
        (slash, "slash"),
        (joining, "prep"),
    ] {
        if flag {
            add(k)
        }
    }
    let mut seen = Vec::new();
    for (idx, w) in s.words.iter().enumerate() {
        let d = idx.abs_diff(pos);
        if d == 0 || d > 8 {
            continue;
        }
        let stem: String = w.lower.chars().take(5).collect();
        if stem.chars().count() >= 3 && !seen.contains(&stem) {
            add(&format!("r{stem}"));
            seen.push(stem.clone());
        }
        if d <= 3 {
            add(&format!(
                "r{}{}{stem}",
                if idx < pos { "-" } else { "+" },
                d - 1
            ))
        }
    }
    let plural = word.lower.ends_with('s');
    let identity = matches!(
        left,
        "имя"
            | "номера"
            | "номер"
            | "название"
            | "тег"
            | "цвет"
            | "логотип"
            | "формы"
            | "профиле"
            | "комнате"
            | "состав"
            | "капитана"
            | "эмблемы"
    );
    let membership =
        s.stems("собра собира участник зрител вступ присоед тренер тренир лобби член приглашен");
    let instrument = ru == "командой"
        && !s.has("нашей своей одной вместе вы всей они мы")
        && s.stems(
            "провер откры закры перевес оплат поменя продат купит постави посмотр узна включ \
                    выключ переве показ сброс снят выдать запуст скрыть получ выгруз смотр сделат \
                    пробит смен удал отправ пополн запрос посмот заказать",
        );
    let interface = s.stems("меню кнопк подсказк клавиш нажми автозаполн хоткей биндер");
    let purpose = right == "для"
        || matches!(right, "чтоб" | "чтобы")
        || s.has("чтобы чтоб") && s.has("какая что");
    let request = purpose
        && s.stems(
            "прода оплат показ включ выключ подск напом вспом провер отправ получ запуска \
                    использ доступ",
        );
    let entry = matches!(
        left,
        "написать"
            | "напиши"
            | "напишите"
            | "писать"
            | "выполнить"
            | "копировать"
            | "юзнуть"
    ) || left == "к" && s.stems("доступ подсказк");
    let value = if word.lower.starts_with("team") {
        if (ru == "команде" && left != "к" && !syntax)
            || human
            || attribute
            || identity
            || joining
            || membership
            || s.stems(
                "набра набира работающ основател открыти создани спорт совместн ищу требу проект \
                    руковод управля работаем лично строител конкурс марафон выбор выбрат горди \
                    бригада",
            )
            || s.has("своей своим одной людьми коллективом курс курса заявку заявке")
            || matches!(left, "в" | "за" | "из" | "с" | "со" | "против") && !syntax
            || right == "из"
            || s.word(pos + 1).ends_with("еров")
        {
            return None;
        }
        let invocation = slash
            && (matches!(left, "через" | "после" | "вместо" | "формат" | "помощью")
                || s.stems("ставит открыва выводит показыва срабатыва работа выполня"));
        if !(typed
            || syntax
            || system
            || usage
            || instrument
            || invocation
            || interface
            || entry
            || request
            || score >= 395 && purpose)
            || score < 100 && !(typed || syntax || invocation || entry || instrument || system)
        {
            return None;
        }
        if plural { "commands" } else { "command" }
    } else {
        if syntax
            || system
            || usage
            || s.stems(
                "приказ полков командир сигнал штаб отдал генера запис программ скрипт кнопк \
                    клавиш",
            )
        {
            return None;
        }
        let owner = (attribute || identity)
            && ru == "команды"
            && !plural
            && (!matches!(left, "имя" | "номер" | "название" | "цвет" | "тег")
                || s.stems("рейтинг присоед лобби игрок участник форма турнир футбол")
                || score < -200);
        if !(owner
            || joining && human && score < -100
            || membership && ru == "команду" && score < -80)
        {
            return None;
        }
        if plural { "teams" } else { "team" }
    };
    change(t, i, i, value)
}

fn infer(m: &Model, s: &Line, t: &Line, ru: bool) -> Vec<Change> {
    let mut edits = Vec::new();
    if s.markers != t.markers || s.literal() || t.literal() {
        return edits;
    }
    if ru {
        let mut names = s.words.iter().enumerate().filter(|(_, w)| {
            matches!(
                w.lower.as_str(),
                "команда"
                    | "команды"
                    | "команду"
                    | "команд"
                    | "командой"
                    | "команде"
                    | "командами"
                    | "командам"
                    | "командах"
            )
        });
        if let Some((pos, _)) = names.next() {
            if names.next().is_none() && s.standalone(pos, pos) {
                edits.extend(intent(m, s, t, pos));
            }
            return edits;
        }
    }
    // Source position does not constrain target position. Combine the
    // strongest source observation with a candidate from the target run.
    let mut votes = vec![0i16; m.classes.len()];
    for (index, w) in s.words.iter().enumerate() {
        if let Some(row) = m.source.get(&w.lower) {
            if !s.unique(&w.lower) || !s.standalone(index, index) {
                return edits;
            }
            for &(id, weight) in row {
                let Some(v) = votes.get_mut(id) else {
                    return edits;
                };
                *v = (*v).max(weight);
            }
        }
    }
    if votes.iter().all(|v| *v == 0) {
        return edits;
    }
    let mut i = 0;
    while i < t.words.len() {
        let w = &t.words[i];
        let mut best = None;
        for j in i..(i + 4).min(t.words.len()) {
            let end = &t.words[j];
            if end.run != w.run {
                break;
            }
            let raw = &t.runs[w.run][w.bytes.start..end.bytes.end];
            if j > i && &t.runs[w.run][t.words[j - 1].bytes.end..end.bytes.start] != " " {
                break;
            }
            let Some(row) = m.target.get(&raw.to_lowercase()) else {
                continue;
            };
            for &(id, weight) in row {
                let Some(&v) = votes.get(id) else { continue };
                // Both sides need support. Prefer the longest matching span,
                // but abstain when two classes survive for the same span.
                if v <= 0 || i32::from(v) + i32::from(weight) < 125 {
                    continue;
                }
                let label = &m.classes[id];
                if label.is_ascii() != ru {
                    continue;
                }
                if t.has(label.split_ascii_whitespace().next_back().unwrap_or(label))
                    || (i..=j).any(|p| {
                        !t.unique(t.word(p))
                            && !matches!(t.word(p), "a" | "the" | "in" | "on" | "of")
                    })
                    || (i..=j).any(|p| t.word(p).len() > 2 && s.has(t.word(p)))
                    || !supported(s, t, i, j, label)
                {
                    continue;
                }
                if let Some(candidate) = change(t, i, j, label) {
                    if best.as_ref().is_some_and(|(k, _)| *k == j) {
                        return vec![];
                    }
                    best = Some((j, candidate));
                }
            }
        }
        if let Some((end, edit)) = best {
            if edits.len() == 4
                || edits
                    .iter()
                    .any(|other| other.value.eq_ignore_ascii_case(&edit.value))
            {
                return vec![];
            }
            edits.push(edit);
            i = end;
        }
        i += 1;
    }
    edits
}

pub(super) fn apply(pair: (&str, &str), doc: &Document, parts: &mut [Part]) {
    let ru = match pair {
        ("ru", "en") => true,
        ("en", "ru") => false,
        _ => return,
    };
    if parts
        .iter()
        .find(|p| !matches!(p.kind, Kind::Color(_)) && !p.text.trim().is_empty())
        .is_some_and(|p| p.text.trim_start().starts_with('/'))
    {
        return;
    }
    if doc.text().len() > 1200
        || parts.len() > 96
        || parts.iter().any(|p| p.text.len() > 2000)
        || doc.text().trim_start().starts_with('/')
    {
        return;
    }
    let Some(s) = Line::read(doc.spans(), 300) else {
        return;
    };
    let Some(m) = model() else { return };
    if !s
        .words
        .iter()
        .any(|w| m.source.contains_key(&w.lower) || ru && w.lower.starts_with("команд"))
    {
        return;
    }
    let Some(t) = Line::read(parts.iter().map(|p| (p.kind, p.text.as_str())), 500) else {
        return;
    };
    let changes = infer(m, &s, &t, ru);
    for edit in changes.into_iter().rev() {
        parts[edit.run].text.replace_range(edit.range, &edit.value);
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
