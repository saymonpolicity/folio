//! Literal search. Public offsets are UTF-16 code units, the same as EM_GETSEL.
//! The matcher folds characters incrementally, without a second copy of the document.
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub case_sensitive: bool,
    pub wrap: bool,
    pub backwards: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            wrap: true,
            backwards: false,
        }
    }
}

fn folded(c: char, sensitive: bool) -> ([char; 3], usize) {
    let mut buf = [c, '\0', '\0'];
    if sensitive {
        return (buf, 1);
    }
    match c {
        'ß' | 'ẞ' => return (['s', 's', '\0'], 2),
        'ς' => return (['σ', '\0', '\0'], 1),
        'ſ' => return (['s', '\0', '\0'], 1),
        'µ' => return (['μ', '\0', '\0'], 1),
        _ if c.is_ascii() => return ([c.to_ascii_lowercase(), '\0', '\0'], 1),
        _ => {}
    }
    let mut n = 0;
    for ch in c.to_lowercase() {
        buf[n] = ch;
        n += 1;
    }
    (buf, n)
}

// Visit overlapping matches in input order. KMP avoids quadratic work on repetitive text.
// Ring entries mark the first character in each case-fold expansion: a search for a
// single "s" must not select half of "ß". Returning true stops the scan.
fn visit(
    text: &str,
    needle: &str,
    sensitive: bool,
    mut hit: impl FnMut(Range<usize>, (u32, u32)) -> bool,
) {
    if needle.is_empty() {
        return;
    }
    let mut pattern = Vec::with_capacity(needle.len());
    for ch in needle.chars() {
        let (letters, n) = folded(ch, sensitive);
        pattern.extend_from_slice(&letters[..n]);
    }
    let len = pattern.len();
    let mut failure = vec![0; len];
    for i in 1..len {
        let mut before = failure[i - 1];
        while before > 0 && pattern[before] != pattern[i] {
            before = failure[before - 1];
        }
        if pattern[before] == pattern[i] {
            before += 1;
        }
        failure[i] = before;
    }

    let mut ring = vec![None; len];
    let mut cursor = 0;
    let mut progress = 0;
    let mut utf16 = 0u32;
    for (byte, ch) in text.char_indices() {
        let end = utf16 + ch.len_utf16() as u32;
        let (letters, n) = folded(ch, sensitive);
        for (j, &letter) in letters[..n].iter().enumerate() {
            ring[cursor] = (j == 0).then_some((byte, utf16));
            cursor += 1;
            if cursor == len {
                cursor = 0;
            }
            while progress > 0 && pattern[progress] != letter {
                progress = failure[progress - 1];
            }
            if pattern[progress] == letter {
                progress += 1;
            }
            if progress == len {
                if j + 1 == n {
                    if let Some((start, unit)) = ring[cursor] {
                        if hit(start..byte + ch.len_utf8(), (unit, end)) {
                            return;
                        }
                    }
                }
                progress = failure[progress - 1];
            }
        }
        utf16 = end;
    }
}

pub fn find(text: &str, needle: &str, selection: (u32, u32), opts: Options) -> Option<(u32, u32)> {
    let start = selection.0.min(selection.1);
    let end = selection.0.max(selection.1);
    let mut candidate = None;
    let mut wrapped = None;
    visit(text, needle, opts.case_sensitive, |_, hit| {
        if opts.backwards {
            if hit.1 <= start {
                candidate = Some(hit);
            } else if candidate.is_some() || !opts.wrap {
                return true;
            }
            wrapped = Some(hit);
        } else if hit.0 >= end {
            candidate = Some(hit);
            return true;
        } else if wrapped.is_none() {
            wrapped = Some(hit);
        }
        false
    });
    candidate.or(if opts.wrap { wrapped } else { None })
}

pub fn matches(text: &str, needle: &str, selection: (u32, u32), case_sensitive: bool) -> bool {
    if selection.0 == selection.1 {
        return false;
    }
    let start = selection.0.min(selection.1);
    let end = selection.0.max(selection.1);
    let mut found = false;
    visit(text, needle, case_sensitive, |_, hit| {
        found = hit == (start, end);
        hit.0 >= start
    });
    found
}

/// Cap expansion before reserving memory. The caller must not modify the control
/// if this returns an error; even a very short query can match millions of times.
pub fn try_replace_all(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> std::io::Result<(String, usize)> {
    replace_limited(
        text,
        needle,
        replacement,
        case_sensitive,
        (128 * 1024 * 1024).max(text.len()),
    )
}

fn replace_limited(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
    limit: usize,
) -> std::io::Result<(String, usize)> {
    let mut offset = 0;
    let mut count = 0;
    let mut length = 0usize;
    visit(text, needle, case_sensitive, |span, _| {
        if span.start >= offset {
            length = length
                .saturating_add(span.start - offset)
                .saturating_add(replacement.len());
            offset = span.end;
            count += 1;
        }
        length > limit
    });
    length = length.saturating_add(text.len() - offset);
    if length > limit {
        return Err(crate::storage::problem(
            std::io::ErrorKind::InvalidData,
            "Replacement would make the document too large",
            "После замены документ превысит допустимый размер",
        ));
    }
    let mut output = String::new();
    output.try_reserve_exact(length).map_err(|_| {
        crate::storage::problem(
            std::io::ErrorKind::OutOfMemory,
            "Not enough memory for replacement",
            "Недостаточно памяти для замены",
        )
    })?;
    offset = 0;
    if count != 0 {
        visit(text, needle, case_sensitive, |span, _| {
            if span.start >= offset {
                output.push_str(&text[offset..span.start]);
                output.push_str(replacement);
                offset = span.end;
            }
            false
        });
    }
    output.push_str(&text[offset..]);
    Ok((output, count))
}

#[cfg(test)]
fn replace_all(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    try_replace_all(text, needle, replacement, case_sensitive)
        .unwrap_or_else(|_| (text.to_owned(), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_match_win32_edit() {
        let s = "A😀\r\nЁж! 🙂ЁЖ";
        let next = Options::default();
        assert_eq!(find(s, "ёж", (0, 0), next), Some((5, 7)));
        assert_eq!(find(s, "ёж", (5, 7), next), Some((11, 13)));
        assert_eq!(find(s, "ёж", (13, 11), next), Some((5, 7)));
        assert_eq!(
            find(
                s,
                "ёж",
                (11, 13),
                Options {
                    wrap: false,
                    ..next
                }
            ),
            None
        );
        assert_eq!(
            find(
                s,
                "ёж",
                (0, 0),
                Options {
                    case_sensitive: true,
                    ..next
                }
            ),
            None
        );
        assert!(matches(s, "ЁЖ", (7, 5), false));
        assert!(!matches(s, "😀", (1, 2), true));
        assert!(matches(s, "😀", (1, 3), true));
    }
    #[test]
    fn backwards_wrap_and_supplementary_characters() {
        let back = Options {
            backwards: true,
            ..Options::default()
        };
        assert_eq!(find("aaa", "aa", (3, 3), back), Some((1, 3)));
        assert_eq!(find("abaaba", "aba", (3, 6), back), Some((0, 3)));
        assert_eq!(find("abaaba", "aba", (0, 3), back), Some((3, 6)));
        assert_eq!(find("a😀🙂", "🙂", (0, 0), back), Some((3, 5)));
        assert_eq!(
            find(
                "aaa",
                "aa",
                (0, 0),
                Options {
                    wrap: false,
                    ..back
                }
            ),
            None
        );
        assert_eq!(find("", "a", (0, 0), back), None);
        assert_eq!(find("hello", "", (0, 0), back), None);
    }
    #[test]
    fn case_expansion_never_cuts_characters() {
        assert_eq!(
            find("Straße", "STRASSE", (0, 0), Options::default()),
            Some((0, 6))
        );
        assert_eq!(find("ß", "s", (0, 0), Options::default()), None);
        assert_eq!(find("İ", "i", (0, 0), Options::default()), None);
        assert_eq!(
            find("İ", "i\u{307}", (0, 0), Options::default()),
            Some((0, 1))
        );
        assert_eq!(replace_all("Σςσ ß", "σ", "s", false), ("sss ß".into(), 3));
    }
    #[test]
    fn reject_excessive_expansion_without_building_the_output() {
        assert!(replace_limited("xxxx", "x", "hello", true, 19).is_err());
        assert!(replace_limited("xxxa", "x", "hello", true, 15).is_err());
        assert_eq!(
            replace_limited("xxxx", "x", "hello", true, 20).unwrap(),
            ("hello".repeat(4), 4)
        );
        assert!(try_replace_all(&"a".repeat(50000), "a", &"🙂".repeat(1000), false).is_err());
    }
    #[test]
    fn replacements_do_not_reprocess_inserted_text() {
        assert_eq!(replace_all("aaa", "aa", "aaa", true), ("aaaa".into(), 1));
        assert_eq!(
            replace_all("ааА🙂а", "а", "аа", false),
            ("аааааа🙂аа".into(), 4)
        );
        assert_eq!(replace_all("abc", "", "x", false), ("abc".into(), 0));
        assert_eq!(replace_all("aaab", "a", "", true), ("b".into(), 3));
    }
}
