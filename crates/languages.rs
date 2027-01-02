//! Supported directions in persisted menu order. Append new languages at the end.
//! Reuse the English picker labels in natural-language model instructions.
pub const LANGUAGES: [(&str, &str); 17] = [
    ("en", "English"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("be", "Belarusian"),
    ("it", "Italian"),
    ("bg", "Bulgarian"),
    ("es", "Spanish"),
    ("de", "German"),
    ("pl", "Polish"),
    ("sr", "Serbian"),
    ("fr", "French"),
    ("ro", "Romanian"),
    ("pt", "Portuguese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("ar", "Arabic"),
    ("he", "Hebrew"),
];
