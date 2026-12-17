use super::{invalid, Encoding, Eol};
use std::{borrow::Cow, io};

pub(super) fn decode(mut raw: Vec<u8>) -> io::Result<(String, Encoding)> {
    let (text, encoding) = if raw.starts_with(b"\xef\xbb\xbf") {
        // Move within the existing allocation instead of holding a second
        // full copy of the document merely to remove three marker bytes.
        raw.copy_within(3.., 0);
        raw.truncate(raw.len() - 3);
        (
            String::from_utf8(raw).map_err(|_| {
                invalid(
                    "Invalid UTF-8 after BOM",
                    "Некорректный текст UTF-8 после BOM",
                )
            })?,
            Encoding::Utf8Bom,
        )
    } else if raw.starts_with(b"\xff\xfe") || raw.starts_with(b"\xfe\xff") {
        let le = raw[0] == 0xff;
        if !raw.len().is_multiple_of(2) {
            return Err(invalid("Truncated UTF-16 file", "Файл UTF-16 неполный"));
        }
        let text = utf16_to_utf8(&raw[2..], le)?;
        (
            text,
            if le {
                Encoding::Utf16Le
            } else {
                Encoding::Utf16Be
            },
        )
    } else {
        match String::from_utf8(raw) {
            Ok(text) => (text, Encoding::Utf8),
            Err(err) => {
                let bytes = err.as_bytes();
                let s = ansi::decode(bytes)?;
                if ansi::encode(&s)? != bytes {
                    return Err(invalid(
                        "ANSI conversion would lose data",
                        "Перекодировка ANSI привела бы к потере данных",
                    ));
                }
                (s, Encoding::Ansi)
            }
        }
    };
    if text.contains('\0') {
        return Err(invalid(
            "NUL bytes cannot be represented in a text control",
            "Редактор не может отобразить нулевые байты в тексте",
        ));
    }
    Ok((text, encoding))
}

fn utf16_to_utf8(body: &[u8], little: bool) -> io::Result<String> {
    let (words, tail) = body.as_chunks::<2>();
    debug_assert!(tail.is_empty());
    let mut words = words.iter().map(|&word| {
        if little {
            u16::from_le_bytes(word)
        } else {
            u16::from_be_bytes(word)
        }
    });
    let mut out = Vec::new();
    out.try_reserve_exact(words.len()).map_err(|_| {
        invalid(
            "Insufficient memory for decoded text",
            "Недостаточно памяти для декодированного текста",
        )
    })?;
    while let Some(u) = words.next() {
        match u {
            0..=0x7f => out.push(u as u8),
            0x80..=0x7ff => {
                out.extend_from_slice(&[0xc0 | (u >> 6) as u8, 0x80 | (u as u8 & 0x3f)])
            }
            0xd800..=0xdfff => {
                let invalid_pair = || {
                    invalid(
                        "Unpaired UTF-16 surrogate",
                        "Некорректная суррогатная пара UTF-16",
                    )
                };
                if u >= 0xdc00 {
                    return Err(invalid_pair());
                }
                let low = words
                    .next()
                    .filter(|n| (0xdc00..=0xdfff).contains(n))
                    .ok_or_else(invalid_pair)?;
                let scalar = 0x1_0000 + (((u - 0xd800) as u32) << 10) + (low - 0xdc00) as u32;
                out.extend_from_slice(&[
                    0xf0 | (scalar >> 18) as u8,
                    0x80 | ((scalar >> 12) as u8 & 0x3f),
                    0x80 | ((scalar >> 6) as u8 & 0x3f),
                    0x80 | (scalar as u8 & 0x3f),
                ]);
            }
            _ => out.extend_from_slice(&[
                0xe0 | (u >> 12) as u8,
                0x80 | ((u >> 6) as u8 & 0x3f),
                0x80 | (u as u8 & 0x3f),
            ]),
        }
    }
    // Check the byte sequences rather than trusting a new unchecked conversion.
    String::from_utf8(out).map_err(|_| invalid("Invalid UTF-16 text", "Некорректный текст UTF-16"))
}
#[cfg(test)]
#[test]
fn utf16_decodes_every_unicode_scalar_in_both_endian_orders() {
    let source: String = (1..=0x10ffff).filter_map(char::from_u32).collect();
    for (encoding, little) in [(Encoding::Utf16Le, true), (Encoding::Utf16Be, false)] {
        let mut raw = Vec::new();
        for unit in std::iter::once(0xfeff).chain(source.encode_utf16()) {
            raw.extend_from_slice(&if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        let (text, got) = decode(raw).unwrap();
        assert_eq!(got, encoding);
        assert!(text == source);
    }
}
pub(super) fn encode(text: &str, encoding: Encoding) -> io::Result<Cow<'_, [u8]>> {
    if text.contains('\0') {
        return Err(invalid(
            "Cannot write a document containing NUL",
            "Нельзя сохранить документ с нулевым символом",
        ));
    }
    let mut raw = Vec::new();
    match encoding {
        Encoding::Utf8 => return Ok(Cow::Borrowed(text.as_bytes())),
        Encoding::Utf8Bom => {
            raw.reserve(3 + text.len());
            raw.extend_from_slice(b"\xef\xbb\xbf");
            raw.extend_from_slice(text.as_bytes());
        }
        Encoding::Utf16Be | Encoding::Utf16Le => {
            let little = encoding == Encoding::Utf16Le;
            raw.reserve(2 + text.len());
            for unit in std::iter::once(0xfeffu16).chain(text.encode_utf16()) {
                let data = if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                raw.extend_from_slice(&data);
            }
        }
        Encoding::Ansi => {
            raw = ansi::encode(text)?;
            if ansi::decode(&raw)? != text {
                return Err(invalid(
                    "Cannot represent this text in ANSI. Choose UTF-8.",
                    "Этот текст нельзя сохранить в ANSI. Выберите UTF-8.",
                ));
            }
        }
    }
    Ok(Cow::Owned(raw))
}

// Skip ordinary text a full vector at a time, including the common case of
// one very long line. SSE2 is part of x86-64; data is unaligned and read only
// inside full 16-byte slices. Other architectures use the scalar fallback.
#[inline]
fn find_break(bytes: &[u8]) -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    if bytes.len() >= 16 {
        use std::arch::x86_64::*;
        let mut chunks = bytes.chunks_exact(16);
        let cr = unsafe { _mm_set1_epi8(13) };
        let lf = unsafe { _mm_set1_epi8(10) };
        for (i, chunk) in (&mut chunks).enumerate() {
            // SAFETY: SSE2 is always available on x86-64; loadu reads exactly
            // 16 bytes, and chunks_exact never yields a shorter slice.
            let mask = unsafe {
                let text = _mm_loadu_si128(chunk.as_ptr().cast());
                _mm_movemask_epi8(_mm_or_si128(
                    _mm_cmpeq_epi8(text, cr),
                    _mm_cmpeq_epi8(text, lf),
                )) as u32
            };
            if mask != 0 {
                return Some(i * 16 + mask.trailing_zeros() as usize);
            }
        }
        let remainder = chunks.remainder();
        return remainder
            .iter()
            .position(|&b| b == b'\r' || b == b'\n')
            .map(|n| bytes.len() - remainder.len() + n);
    }
    bytes.iter().position(|&b| b == b'\r' || b == b'\n')
}

// Every break is one logical boundary, even on a mixture of CRLF, LF and CR.
// Return byte offsets so non-ASCII text only has to be copied, not transcoded.
fn breaks(s: &str) -> impl Iterator<Item = (usize, Eol)> + '_ {
    let b = s.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        let here = i + find_break(&b[i..])?;
        let eol = match b[here] {
            b'\r' if b.get(here + 1) == Some(&b'\n') => Eol::CrLf,
            b'\r' => Eol::Cr,
            _ => Eol::Lf,
        };
        i = here + as_str(eol).len();
        Some((here, eol))
    })
}

#[cfg(test)]
mod scan_tests {
    use super::*;

    #[test]
    fn find_break_at_every_alignment_and_boundary() {
        for len in 0..=96 {
            for start in 0..=len {
                for marker in [b'\r', b'\n'] {
                    let mut body = vec![0xf3u8; len];
                    for p in 0..len {
                        body[p] = marker;
                        assert_eq!(find_break(&body[start..]), (p >= start).then(|| p - start));
                        body[p] = 0xf3;
                    }
                    assert_eq!(find_break(&body[start..]), None);
                }
            }
        }
    }

    #[test]
    fn mixed_breaks_and_non_ascii_across_vector_edges() {
        for leading in 0..=64 {
            let t = format!("{}😀a\r\n\rК\n\n末\r", "a".repeat(leading));
            let points = [5, 7, 10, 11, 15].map(|i| i + leading);
            let expected = [
                (points[0], Eol::CrLf),
                (points[1], Eol::Cr),
                (points[2], Eol::Lf),
                (points[3], Eol::Lf),
                (points[4], Eol::Cr),
            ];
            assert_eq!(breaks(&t).collect::<Vec<_>>(), expected);
            let (v, e, mixed) = for_edit(t.clone());
            assert_eq!(e, Eol::CrLf);
            assert_eq!(for_disk(&v, e, &mixed).0, t);
        }
    }
}

fn as_str(eol: Eol) -> &'static str {
    match eol {
        Eol::CrLf => "\r\n",
        Eol::Lf => "\n",
        Eol::Cr => "\r",
    }
}

pub(super) fn for_edit(text: String) -> (String, Eol, Vec<Eol>) {
    let mut first = Eol::CrLf;
    let mut mixed = Vec::new();
    let mut extra = 0;
    for (i, (_, kind)) in breaks(&text).enumerate() {
        if i == 0 {
            first = kind;
        }
        if kind != first && mixed.is_empty() {
            mixed.resize(i, first);
        }
        if !mixed.is_empty() {
            mixed.push(kind);
        }
        if kind != Eol::CrLf {
            extra += 1;
        }
    }
    if extra == 0 {
        return (text, first, mixed);
    }
    let mut out = String::with_capacity(text.len() + extra);
    let mut pos = 0;
    for (at, kind) in breaks(&text) {
        out.push_str(&text[pos..at]);
        out.push_str("\r\n");
        pos = at + as_str(kind).len();
    }
    out.push_str(&text[pos..]);
    (out, first, mixed)
}

// Preserve original mixed breaks when the number of lines hasn't changed.
// A changed EOL setting or line count explicitly normalizes to the selected style.
pub(super) fn for_disk<'a>(text: &'a str, eol: Eol, mixed: &[Eol]) -> (Cow<'a, str>, bool) {
    let keep = !mixed.is_empty() && breaks(text).count() == mixed.len();
    if !keep && breaks(text).all(|(_, k)| k == eol) {
        return (Cow::Borrowed(text), false);
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (index, (at, kind)) in breaks(text).enumerate() {
        out.push_str(&text[pos..at]);
        out.push_str(as_str(if keep { mixed[index] } else { eol }));
        pos = at + as_str(kind).len();
    }
    out.push_str(&text[pos..]);
    (Cow::Owned(out), keep)
}

#[cfg(windows)]
mod ansi {
    use super::invalid;
    use std::{io, ptr};

    #[link(name = "kernel32")]
    extern "system" {
        fn GetACP() -> u32;
        fn MultiByteToWideChar(
            cp: u32,
            flags: u32,
            src: *const u8,
            len: i32,
            dst: *mut u16,
            cap: i32,
        ) -> i32;
        fn WideCharToMultiByte(
            cp: u32,
            flags: u32,
            src: *const u16,
            len: i32,
            dst: *mut u8,
            cap: i32,
            default_char: *const u8,
            used_default: *mut i32,
        ) -> i32;
    }

    pub(super) fn decode(data: &[u8]) -> io::Result<String> {
        if data.is_empty() {
            return Ok(String::new());
        }
        let n = i32::try_from(data.len()).map_err(|_| {
            invalid(
                "ANSI document too large",
                "Документ слишком большой для преобразования ANSI",
            )
        })?;
        // MB_ERR_INVALID_CHARS: reject malformed sequences; no replacement glyphs.
        unsafe {
            let required = MultiByteToWideChar(0, 8, data.as_ptr(), n, ptr::null_mut(), 0);
            if required == 0 {
                return Err(invalid(
                    "Invalid UTF-8 or system ANSI text",
                    "Текст не соответствует UTF-8 или системной кодировке ANSI",
                ));
            }
            let mut out = vec![0u16; required as usize];
            if MultiByteToWideChar(0, 8, data.as_ptr(), n, out.as_mut_ptr(), required) != required {
                return Err(io::Error::last_os_error());
            }
            String::from_utf16(&out).map_err(|_| {
                invalid(
                    "Invalid conversion from ANSI",
                    "Не удалось преобразовать текст из ANSI",
                )
            })
        }
    }

    pub(super) fn encode(text: &str) -> io::Result<Vec<u8>> {
        if text.is_empty() {
            return Ok(vec![]);
        }
        let cp = unsafe { GetACP() };
        if cp == 65001 {
            return Ok(text.as_bytes().to_vec());
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let n = i32::try_from(wide.len()).map_err(|_| {
            invalid(
                "ANSI document too large",
                "Документ слишком большой для преобразования ANSI",
            )
        })?;
        // WC_NO_BEST_FIT_CHARS. For GB18030 only 0/WC_ERR_INVALID_CHARS is legal;
        // the caller also checks the entire round trip for every code page.
        let flags = if cp == 54936 { 0 } else { 0x400 };
        let mut replaced = 0;
        let status = if cp == 54936 {
            ptr::null_mut()
        } else {
            &mut replaced as *mut i32
        };
        unsafe {
            let required = WideCharToMultiByte(
                cp,
                flags,
                wide.as_ptr(),
                n,
                ptr::null_mut(),
                0,
                ptr::null(),
                status,
            );
            if required == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut out = vec![0u8; required as usize];
            if WideCharToMultiByte(
                cp,
                flags,
                wide.as_ptr(),
                n,
                out.as_mut_ptr(),
                required,
                ptr::null(),
                status,
            ) != required
            {
                return Err(io::Error::last_os_error());
            }
            if replaced != 0 {
                return Err(invalid(
                    "Cannot represent this text in ANSI. Choose UTF-8.",
                    "Этот текст нельзя сохранить в ANSI. Выберите UTF-8.",
                ));
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
mod ansi {
    use super::{invalid, io};
    pub(super) fn decode(_: &[u8]) -> io::Result<String> {
        Err(invalid(
            "System ANSI requires Windows",
            "Системная кодировка ANSI требует Windows",
        ))
    }
    pub(super) fn encode(_: &str) -> io::Result<Vec<u8>> {
        Err(invalid(
            "System ANSI requires Windows",
            "Системная кодировка ANSI требует Windows",
        ))
    }
}
