//! Strict conversion at the boundary between native bytes and Unicode.
use encoding_rs::{EUC_KR, Encoding, UTF_8, WINDOWS_1251, WINDOWS_1252};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Cp1251,
    Cp1252,
    Cp1250,
    Cp949,
    Utf8,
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
    fn codec(self) -> &'static Encoding {
        match self {
            Self::Cp1251 => WINDOWS_1251,
            Self::Cp1250 => encoding_rs::WINDOWS_1250,
            Self::Cp1252 => WINDOWS_1252,
            // WHATWG EUC-KR includes the Windows-949 extensions.
            Self::Cp949 => EUC_KR,
            Self::Utf8 => UTF_8,
        }
    }

    pub fn decode(self, raw: &[u8]) -> Result<String, Error> {
        self.codec()
            .decode_without_bom_handling_and_without_replacement(raw)
            .map(|s| s.into_owned())
            .ok_or(Error::InvalidBytes)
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
        let (bytes, _, loss) = self.codec().encode(text);
        if loss || self.decode(&bytes).as_deref() != Ok(text) {
            return Err(Error::Unrepresentable);
        }
        if bytes.len() > max_bytes {
            return Err(Error::TooLong);
        }
        Ok(bytes.into_owned())
    }
}

/// Distinct, strictly decodable previews. No automatic choice on ambiguity.
pub fn previews(raw: &[u8]) -> Vec<(Page, String)> {
    let mut samples = Vec::new();
    for page in [Page::Utf8, Page::Cp1251, Page::Cp1252, Page::Cp949] {
        if let Ok(value) = page.decode(raw)
            && !samples.iter().any(|(_, v)| v == &value)
        {
            samples.push((page, value));
        }
    }
    samples
}
