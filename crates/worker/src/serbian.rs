// Serbian has two standard alphabets. Convert only model output, after
// alignment, so an expanded digraph inherits the original letter's style.
pub fn latin(text: &str) -> String {
    const CYR: &str = "абвгдђежзијклљмнњопрстћуфхцчџш";
    const LAT: [&str; 30] = [
        "a", "b", "v", "g", "d", "đ", "e", "ž", "z", "i", "j", "k", "l", "lj", "m", "n", "nj", "o",
        "p", "r", "s", "t", "ć", "u", "f", "h", "c", "č", "dž", "š",
    ];
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut previous_upper = false;
    while let Some(c) = chars.next() {
        let upper = c.is_uppercase();
        let lower = c.to_lowercase().next().unwrap();
        if let Some(i) = CYR.chars().position(|x| x == lower) {
            let caps = previous_upper || chars.peek().is_some_and(|x| x.is_uppercase());
            for (j, ch) in LAT[i].chars().enumerate() {
                if upper && (j == 0 || caps) {
                    result.extend(ch.to_uppercase());
                } else {
                    result.push(ch);
                }
            }
        } else {
            result.push(c);
        }
        previous_upper = upper;
    }
    result
}

#[test]
fn serbian_alphabets() {
    assert_eq!(
        latin("Људи, Његош, Џони, Ђорђе, Чачак, Ћирилица!"),
        "Ljudi, Njegoš, Džoni, Đorđe, Čačak, Ćirilica!"
    );
    assert_eq!(
        latin("0:ЉУБАВ\x1f1: КОЊ 42, već 中 عربית"),
        "0:LJUBAV\x1f1: KONJ 42, već 中 عربית"
    );
}
