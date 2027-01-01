use crate::{Document, Kind};

/// A draw may inherit a non-white color. Only exact, unique RGB matches
/// from the active game palette are representable after a style change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BasePaint(u8);

const PALETTE: [(usize, &str); 7] = [
    (0, "~r~"),
    (1, "~g~"),
    (2, "~b~"),
    (4, "~w~"),
    (5, "~l~"),
    (7, "~p~"),
    (11, "~y~"),
];

impl BasePaint {
    pub fn from_rgb(rgb: [u8; 3], palette: &[u8; 48]) -> Option<Self> {
        let mut matches = PALETTE
            .iter()
            .enumerate()
            .filter(|(_, (slot, _))| palette[4 * slot..4 * slot + 3] == rgb);
        let (i, _) = matches.next()?;
        matches.next().is_none().then_some(Self(i as u8))
    }

    pub fn code(self) -> &'static str {
        PALETTE[self.0 as usize].1
    }
}

impl Document {
    pub fn base_paint(&self) -> Option<BasePaint> {
        self.base_paint
    }
}

/// A native color selection and any adjacent modifiers form one paint.
/// Keys, arrows, line breaks and unknown instructions remain hard boundaries.
pub fn is_paint(value: &str) -> bool {
    let (codes, rest) = value.as_bytes().as_chunks::<3>();
    !codes.is_empty() && rest.is_empty() && codes.iter().all(|c| is_paint_code(c))
}

pub fn is_paint_code(value: &[u8]) -> bool {
    matches!(
        value,
        [
            b'~',
            b'l' | b'r'
                | b'R'
                | b'g'
                | b'G'
                | b'b'
                | b'B'
                | b'p'
                | b'P'
                | b'y'
                | b'Y'
                | b'w'
                | b'W'
                | b's'
                | b'S'
                | b'h'
                | b'H',
            b'~'
        ]
    )
}

/// A translated phrase may permute its explicit colors. Match whole paint
/// sequences within the same protected field. Discontinuous alignments can
/// repeat an existing color or restore the verified native base. Relative
/// highlighting needs its original predecessor and cannot move on its own.
pub(crate) fn same_layout(
    source: &Document,
    output: &Document,
    protected: impl Fn(&(Kind, &str)) -> bool + Copy,
) -> bool {
    if source
        .spans()
        .filter(protected)
        .eq(output.spans().filter(protected))
    {
        return true;
    }
    let mut before = source.spans().filter(protected).peekable();
    let mut after = output.spans().filter(protected).peekable();
    let absolute = |(kind, s): &(Kind, &str)| {
        *kind == Kind::Control && is_paint(s) && !s.as_bytes()[1].eq_ignore_ascii_case(&b'h')
    };
    loop {
        let mut a = Vec::new();
        let mut b = Vec::new();
        while let Some((_, s)) = before.next_if(absolute) {
            a.push(s);
        }
        while let Some((_, s)) = after.next_if(absolute) {
            b.push(s);
        }
        a.sort_unstable();
        b.sort_unstable();
        a.dedup();
        b.dedup();
        if !a.is_empty()
            && let Some(base) = source.base_paint()
            && !a.contains(&base.code())
        {
            b.retain(|&s| s != base.code());
        }
        if a != b {
            return false;
        }
        let left = before.next();
        let right = after.next();
        if left != right {
            return false;
        }
        if left.is_none() {
            return true;
        }
        if left.is_some_and(|(k, s)| k == Kind::Control && is_paint(s)) {
            return false;
        }
    }
}
