//! Removes secrets from text before it is kept or shown: rclone's stderr
//! and error messages. First every known secret value (registered when an
//! account is handed to rclone, also in rclone's obscured form), then, as a
//! second line of defence, values after keys that usually carry secrets.

use std::sync::RwLock;

const MASK: &str = "***";

/// Shorter values are not registered: masking them would garble ordinary
/// text, and real tokens and app passwords are much longer.
const MIN_KNOWN: usize = 6;

/// Keys whose value is masked wherever they appear, case-insensitively.
const KEYS: [&str; 7] = ["access_token", "refresh_token", "token", "password", "pass", "bearer ", "basic "];

#[derive(Default)]
pub struct Redactor {
    known: RwLock<Vec<String>>,
}

impl Redactor {
    /// Registers a secret value; from now on it never appears in output.
    pub fn add(&self, value: &str) {
        if value.len() < MIN_KNOWN {
            return;
        }
        let mut known = self.known.write().expect("redactor lock");
        if !known.iter().any(|k| k == value) {
            known.push(value.to_owned());
            // Longest first, so a value containing another is masked whole.
            known.sort_by_key(|k| std::cmp::Reverse(k.len()));
        }
    }

    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for value in self.known.read().expect("redactor lock").iter() {
            if out.contains(value.as_str()) {
                out = out.replace(value.as_str(), MASK);
            }
        }
        mask_after_keys(&out)
    }
}

/// Masks the value after each key in [`KEYS`]: skips `"`, `'`, `:`, `=` and
/// spaces, then masks up to the next space, quote, comma or brace.
fn mask_after_keys(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < text.len() {
        for key in KEYS {
            if lower[i..].starts_with(key) && boundary_before(&lower, i) {
                let mut j = i + key.len();
                let start_sep = j;
                while j < text.len() && matches!(text.as_bytes()[j], b'"' | b'\'' | b':' | b'=' | b' ' | b'\\') {
                    j += 1;
                }
                // A key without a separator is an ordinary word ("passed").
                if j == start_sep && !key.ends_with(' ') {
                    continue;
                }
                let value_start = j;
                while j < text.len() && !matches!(text.as_bytes()[j], b' ' | b'"' | b'\'' | b',' | b'}' | b'\\' | b'\n') {
                    j += 1;
                }
                out.push_str(&text[i..value_start]);
                if j > value_start {
                    out.push_str(MASK);
                }
                i = j;
                continue 'outer;
            }
        }
        let ch = text[i..].chars().next().expect("index is on a char boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// True if the key at `i` does not continue a longer word ("bypass").
fn boundary_before(lower: &str, i: usize) -> bool {
    i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_known_values_everywhere() {
        let r = Redactor::default();
        r.add("GEHEIM-abcdef");
        r.add("ATcmGaTpMeNwA4mRacYm2TrR4xu1Q-tG");
        assert_eq!(
            r.apply("Get http://host/GEHEIM-abcdef: refused; pass ATcmGaTpMeNwA4mRacYm2TrR4xu1Q-tG"),
            "Get http://host/***: refused; pass ***"
        );
    }

    #[test]
    fn ignores_short_values() {
        let r = Redactor::default();
        r.add("abc");
        assert_eq!(r.apply("abc"), "abc");
    }

    #[test]
    fn masks_values_after_secret_keys() {
        let r = Redactor::default();
        assert_eq!(r.apply(r#"{"access_token":"eyJ0eXAi","expiry":"2030"}"#), r#"{"access_token":"***","expiry":"2030"}"#);
        assert_eq!(r.apply("token = abc.def"), "token = ***");
        assert_eq!(r.apply("Authorization: Bearer eyJabc"), "Authorization: Bearer ***");
        assert_eq!(r.apply("Authorization: Basic dTpw"), "Authorization: Basic ***");
        assert_eq!(r.apply("pass=xyz123 user=ü"), "pass=*** user=ü");
        assert_eq!(r.apply(r#"\"refresh_token\":\"M.C5\""#), r#"\"refresh_token\":\"***\""#);
    }

    #[test]
    fn leaves_ordinary_words_alone() {
        let r = Redactor::default();
        let text = "Copied (new) Ärger.txt; checks passed; bypass tokens? no; tokenised";
        assert_eq!(r.apply(text), text);
    }
}
