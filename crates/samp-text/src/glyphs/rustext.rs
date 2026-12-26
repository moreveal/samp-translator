mod rows;
use rows::ROWS;

// Keep output restricted to the original audited character set.
pub(super) const fn column(index: usize) -> [u8; 68] {
    let mut codes = [0; 68];
    let mut i = 0;
    while i < codes.len() {
        codes[i] = ROWS[i].1[index];
        i += 1;
    }
    codes
}

// Count each profile once per letter. A shared digit must represent both
// cases in the same column. A tie leaves the digit untouched.
const fn digit_slots() -> [Option<(char, char)>; 10] {
    let mut slots = [None; 10];
    let mut best = [0; 10];
    let mut i = 0;
    while i < 33 {
        let (upper, a) = ROWS[i];
        let (lower, b) = ROWS[i + 33];
        let mut counts = [0; 10];
        let mut j = 0;
        while j < a.len() {
            if a[j].is_ascii_digit() && a[j] == b[j] {
                let d = (a[j] - b'0') as usize;
                counts[d] += 1;
                if counts[d] > best[d] {
                    best[d] = counts[d];
                    slots[d] = Some((upper, lower));
                } else if counts[d] == best[d] {
                    slots[d] = None;
                }
            }
            j += 1;
        }
        i += 1;
    }
    slots
}

pub(super) const DIGITS: [Option<(char, char)>; 10] = digit_slots();

#[cfg(test)]
#[test]
fn columns_match_the_public_alphabet() {
    assert_eq!(
        ROWS.iter().take(68).map(|row| row.0).collect::<String>(),
        super::LETTERS
    );
    assert_eq!(
        DIGITS,
        [
            None,
            None,
            None,
            Some(('З', 'з')),
            Some(('Ч', 'ч')),
            None,
            Some(('Б', 'б')),
            None,
            None,
            None
        ]
    );
}
