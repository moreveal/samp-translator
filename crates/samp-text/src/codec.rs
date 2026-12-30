//! Strict conversion at the boundary between native bytes and Unicode.
// The first five slots are also used by native editor fixtures.
macro_rules! pages {
    ($($page:ident => ($id:literal, $codec:ident)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(u8)]
        pub enum Page { $($page),+ }

        impl Page {
            pub const ALL: [Page; 15] = [$(Self::$page),+];

            pub fn windows_id(self) -> u32 {
                match self { $(Self::$page => $id),+ }
            }

            pub fn from_id(id: u32) -> Option<Self> {
                match id { $($id => Some(Self::$page),)+ _ => None }
            }

            #[cfg(any(not(windows), test))]
            fn portable(self) -> &'static encoding_rs::Encoding {
                match self { $(Self::$page => encoding_rs::$codec),+ }
            }
        }
    };
}

pages! {
    Cp1251 => (1251, WINDOWS_1251),
    Cp1252 => (1252, WINDOWS_1252),
    Cp949 => (949, EUC_KR),
    Utf8 => (65001, UTF_8),
    Cp1250 => (1250, WINDOWS_1250),
    Cp1253 => (1253, WINDOWS_1253),
    Cp1254 => (1254, WINDOWS_1254),
    Cp1255 => (1255, WINDOWS_1255),
    Cp1256 => (1256, WINDOWS_1256),
    Cp1257 => (1257, WINDOWS_1257),
    Cp1258 => (1258, WINDOWS_1258),
    Cp874 => (874, WINDOWS_874),
    Cp932 => (932, SHIFT_JIS),
    Cp936 => (936, GBK),
    Cp950 => (950, BIG5),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidBytes,
    Unrepresentable,
    TooLong,
    Control,
    Command,
}

impl Page {
    pub fn decode(self, raw: &[u8]) -> Result<String, Error> {
        if self == Self::Utf8 || raw.is_ascii() {
            return std::str::from_utf8(raw)
                .map(str::to_owned)
                .map_err(|_| Error::InvalidBytes);
        }
        #[cfg(windows)]
        let value = windows_codec::decode(self.windows_id(), raw);
        #[cfg(not(windows))]
        let value = self
            .portable()
            .decode_without_bom_handling_and_without_replacement(raw)
            .map(|s| s.into_owned());
        value.ok_or(Error::InvalidBytes)
    }

    /// Only for a translated, single-line chat draft. Never split or substitute.
    pub fn encode_chat(self, text: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
        if text.trim_start().starts_with('/') {
            return Err(Error::Command);
        }
        if text.chars().any(char::is_control) {
            return Err(Error::Control);
        }
        self.encode_display(text, max_bytes)
    }

    /// Native display buffers can contain table separators, never embedded NUL.
    pub fn encode_display(self, text: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
        if text.contains('\0') {
            return Err(Error::Control);
        }
        let bytes = if self == Self::Utf8 || text.is_ascii() {
            text.as_bytes().to_vec()
        } else {
            #[cfg(windows)]
            let value = windows_codec::encode(self.windows_id(), text);
            #[cfg(not(windows))]
            let value = {
                let (bytes, _, loss) = self.portable().encode(text);
                (!loss).then(|| bytes.into_owned())
            };
            value.ok_or(Error::Unrepresentable)?
        };
        if self.decode(&bytes).as_deref() != Ok(text) {
            return Err(Error::Unrepresentable);
        }
        if bytes.len() > max_bytes {
            return Err(Error::TooLong);
        }
        Ok(bytes)
    }
}

/// Distinct, strictly decodable previews. No automatic choice on ambiguity.
pub fn previews(raw: &[u8]) -> Vec<(Page, String)> {
    let mut samples = Vec::new();
    for page in Page::ALL {
        if let Ok(value) = page.decode(raw)
            && !samples.iter().any(|(_, v)| v == &value)
        {
            samples.push((page, value));
        }
    }
    samples
}

#[test]
fn windows_pages() {
    use Page::*;
    for (page, sample) in [
        (Cp1251, "Юя"),
        (Cp1252, "£œ"),
        (Cp949, "갂한"),
        (Utf8, "ČŠ🚌"),
        (Cp1250, "ČŠć"),
        (Cp1253, "Ως"),
        (Cp1254, "Ğı"),
        (Cp1255, "אב"),
        (Cp1256, "عش"),
        (Cp1257, "Ķė"),
        (Cp1258, "ơ\u{303}"),
        (Cp874, "ไทย"),
        (Cp932, "髙ア"),
        (Cp936, "汉€"),
        (Cp950, "車學"),
    ] {
        let (expected, _, loss) = page.portable().encode(sample);
        assert!(!loss, "{page:?}");
        assert_eq!(Page::from_id(page.windows_id()), Some(page));
        assert_eq!(
            page.encode_display(sample, 64).as_deref(),
            Ok(expected.as_ref()),
            "{page:?}"
        );
        assert_eq!(page.decode(&expected).as_deref(), Ok(sample), "{page:?}");
    }
    for page in [Cp932, Cp936, Cp949, Cp950] {
        assert_eq!(page.decode(&[0x81]), Err(Error::InvalidBytes));
    }
    assert_eq!(Cp1251.encode_chat("Č Š", 128), Err(Error::Unrepresentable));
}

#[cfg(windows)]
#[test]
fn windows_extensions_are_not_web_encodings() {
    // WHATWG GBK also decodes GB18030 four-byte sequences.
    let four = [0x81, 0x30, 0x81, 0x30];
    assert!(
        Page::Cp936
            .portable()
            .decode_without_bom_handling_and_without_replacement(&four)
            .is_some()
    );
    assert_eq!(Page::Cp936.decode(&four), Err(Error::InvalidBytes));
    // Big5-HKSCS maps this pair to two scalars, unlike Windows 950.
    assert_ne!(Page::Cp950.decode(&[0x88, 0x62]).as_deref(), Ok("Ê\u{304}"));
}
