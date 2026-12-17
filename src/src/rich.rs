//! Native Markdown surface. Formatting is transient: the original characters
//! (including the hidden markers) are the only data that ever enters storage.
//! X64 SDK layouts follow Richedit.h (pack 4) and TOM.h.
use crate::win::*;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::OnceLock,
};
const USER: u32 = 1024;
const C_BOLD: u32 = 1;
const C_ITALIC: u32 = 2;
const C_UNDER: u32 = 4;
const C_STRIKE: u32 = 8;
const C_HIDDEN: u32 = 0x100;
const C_COLOR: u32 = 0x4000_0000;
const C_SIZE: u32 = 0x8000_0000;
const C_FACE: u32 = 0x2000_0000;
pub const LIMIT: usize = 512 * 1024;
pub const CLASS: &str = "RICHEDIT50W";
#[link(name = "user32")]
extern "system" {
    fn GetClassNameW(h: H, name: *mut u16, n: i32) -> i32;
}
pub fn is_rich(h: H) -> bool {
    if h.is_null() {
        return false;
    }
    let mut buf = [0u16; 16];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    n == CLASS.len() as i32
        && buf[..n as usize]
            .iter()
            .zip(CLASS.bytes())
            .all(|(&a, b)| a < 128 && (a as u8).eq_ignore_ascii_case(&b))
}
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| unsafe {
        !LoadLibraryExW(wide("msftedit.dll").as_ptr(), NIL, 0x800).is_null()
    })
}
#[repr(C, packed(4))]
struct TextSpec {
    bytes: u32,
    flags: u32,
    page: u32,
    default: H,
    used: H,
}
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Range {
    a: i32,
    b: i32,
}
#[repr(C)]
struct Format {
    cb: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch: u8,
    face: [u16; 32],
    tail: [u8; 26],
}
const _: () = assert!(size_of::<TextSpec>() == 28 && size_of::<Format>() == 116);
impl Format {
    fn new(mask: u32, effects: u32) -> Self {
        let mut v: Self = unsafe { zeroed() };
        v.cb = size_of::<Self>() as u32;
        v.mask = mask;
        v.effects = effects;
        v
    }
    fn font(&mut self, face: &str) {
        self.mask |= C_FACE;
        for (dst, c) in self.face[..31].iter_mut().zip(face.encode_utf16()) {
            *dst = c
        }
    }
}

pub fn is_plain(h: H) -> bool {
    is_rich(h) && send(h, USER + 90, 0, 0) & 1 != 0 // EM_GETTEXTMODE, TM_PLAINTEXT
}
pub fn is_formatted(h: H) -> bool {
    is_rich(h) && send(h, USER + 90, 0, 0) & 1 == 0
}
pub fn native_selection(h: H) -> (u32, u32) {
    let r = range(h);
    (r.a.max(0) as u32, r.b.max(0) as u32)
}
pub fn native_length(h: H) -> i32 {
    let spec = [0x0au32, 1200]; // PRECISE|NUMCHARS, native CR paragraphs.
    send(h, USER + 95, spec.as_ptr() as usize, 0).max(0) as i32
}
pub fn native_line_from_char(h: H, pos: u32) -> isize {
    send(h, USER + 54, 0, pos as isize) // EM_EXLINEFROMCHAR, full-width position.
}

#[repr(C, packed(4))]
struct EditStream {
    cookie: usize,
    error: u32,
    callback: unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32,
}
const _: () = assert!(size_of::<EditStream>() == 20);
struct Input<'a> {
    bytes: &'a [u8],
    offset: usize,
}
unsafe extern "system" fn take_input(
    cookie: usize, target: *mut u8, capacity: i32, count: *mut i32,
) -> u32 {
    if cookie == 0 || count.is_null() || capacity < 0 || (capacity > 0 && target.is_null()) {
        return 1;
    }
    let input = &mut *(cookie as *mut Input<'_>);
    let n = (capacity as usize & !1).min(input.bytes.len() - input.offset);
    if n > 0 {
        std::ptr::copy_nonoverlapping(input.bytes.as_ptr().add(input.offset), target, n);
        input.offset += n;
    }
    *count = n as i32;
    0
}
const PLAIN_LIMIT: usize = 128 * 1024;
pub fn should_stream(text: &str, wrap: bool) -> bool {
    // Keep classic EDIT startup and native no-wrap behavior. Use the streaming
    // engine only for the large, wrapped documents measured in this candidate.
    cfg!(feature = "fast-plain-editor") && wrap && text.len() >= PLAIN_LIMIT
}
pub fn start_plain(h: H) -> bool {
    if send(h, USER + 89, 1 | 8 | 32, 0) != 0 { // plain, multi-level undo, Unicode
        return false;
    }
    send(h, USER + 53, 0, 0x7fff_fffe); // EM_EXLIMITTEXT
    send(h, USER + 275, 0x44, 0x44); // no native table/math conversion
    send(h, USER + 91, 0, 0); // no automatic URL formatting
    true
}
pub fn stream_plain(h: H, native_nul: &[u16], exact: &str) -> bool {
    let Some((&0, native)) = native_nul.split_last() else {
        return false;
    };
    let bytes = unsafe {
        // Native input storage lives until the synchronous EM_STREAMIN returns.
        std::slice::from_raw_parts(native.as_ptr().cast::<u8>(), std::mem::size_of_val(native))
    };
    let mut input = Input { bytes, offset: 0 };
    let mut stream = EditStream {
        cookie: &mut input as *mut Input<'_> as usize,
        error: 0,
        callback: take_input,
    };
    let Some(freeze) = Freeze::begin(h) else {
        return false;
    };
    send(h, USER + 73, 1 | 16, &mut stream as *mut _ as isize); // SF_TEXT|SF_UNICODE
    drop(freeze);
    if stream.error != 0 || input.offset != bytes.len() {
        return false;
    }
    send(h, USER + 69, 0, 1); // ENM_CHANGE, only after data is complete.
    send(h, 0xcd, 0, 0);
    send(h, EM_SETMODIFY, 0, 0);
    set(h, 0, 0);
    // Plain RichEdit internally uses CR. Validate every original CRLF/codepoint,
    // and fall back to legacy EDIT if this OS cannot represent the text exactly.
    read(h).as_deref() == Some(exact)
}
struct Freeze(H);
impl Freeze {
    fn begin(h: H) -> Option<Self> {
        let doc = UndoPause::document(h)?;
        unsafe {
            if Self::invoke(doc, 18) < 0 {
                UndoPause::release(doc);
                None
            } else {
                Some(Self(doc))
            }
        }
    }
    unsafe fn invoke(doc: H, index: usize) -> i32 {
        let f: unsafe extern "system" fn(H, *mut i32) -> i32 =
            std::mem::transmute(UndoPause::slot(doc, index));
        let mut depth = 0;
        f(doc, &mut depth)
    }
}
impl Drop for Freeze {
    fn drop(&mut self) {
        unsafe {
            Self::invoke(self.0, 19);
            UndoPause::release(self.0);
        }
    }
}

pub fn read(h: H) -> Option<String> {
    let spec = [0x0bu32, 1200]; // GTL_PRECISE|GTL_USECRLF|GTL_NUMCHARS
    let n = send(h, USER + 95, spec.as_ptr() as usize, 0);
    if !(0..0x3fff_ffff).contains(&n) {
        return None;
    }
    let mut buf = Vec::<u16>::new();
    buf.try_reserve_exact(n as usize + 1).ok()?;
    buf.resize(n as usize + 1, 0);
    let opts = TextSpec {
        bytes: 2 * (n as u32 + 1),
        flags: 1,
        page: 1200,
        default: NIL,
        used: NIL,
    };
    let count = send(h, USER + 94, &opts as *const _ as _, buf.as_mut_ptr() as _);
    if count != n {
        return None;
    }
    String::from_utf16(&buf[..count as usize]).ok()
}
fn range(h: H) -> Range {
    let mut r = Range::default();
    send(h, USER + 52, 0, &mut r as *mut _ as _);
    r
}
fn set(h: H, a: i32, b: i32) {
    let r = Range { a, b };
    send(h, USER + 55, 0, &r as *const _ as _);
}
fn convert(text: &str, (a, b): (u32, u32), get: bool) -> (u32, u32) {
    // TOM counts each paragraph as one CR; editor and session offsets count CRLF.
    if b == 0 {
        return (0, 0);
    }
    let (mut ca, mut cb) = (a, b);
    let mut pos = 0u32;
    for ch in text.chars() {
        if pos >= b {
            break;
        }
        if ch == '\r' {
            if pos < a {
                ca = if get { ca + 1 } else { ca.saturating_sub(1) }
            }
            if pos < b {
                cb = if get { cb + 1 } else { cb.saturating_sub(1) }
            }
            if get {
                continue;
            }
        }
        pos += ch.len_utf16() as u32;
    }
    (ca, cb)
}

#[repr(C)]
struct TextRange {
    where_: Range,
    text: *mut u16,
}
// A checkpoint after editing near the start should not copy the whole document
// just to count paragraph breaks before the caret. Fall back on any unexpected
// native range result (including old controls reporting a partial surrogate).
fn plain_prefix_to_session(h: H, (a, b): (u32, u32)) -> Option<(u32, u32)> {
    let b = b as usize;
    if b > 4096 {
        return None;
    }
    let mut v = vec![0u16; b * 2 + 1];
    let spec = TextRange {
        where_: Range { a: 0, b: b as i32 },
        text: v.as_mut_ptr(),
    };
    let n = send(h, USER + 75, 0, &spec as *const _ as isize);
    if n < b as isize || n > (b * 2) as isize {
        return None;
    }
    let v = &v[..n as usize];
    let (mut i, mut native, mut chars, mut lo) = (0, 0, 0, 0);
    while native < b && i < v.len() {
        let newline = matches!(v[i], 10 | 13);
        let paired = v[i] == 13 && v.get(i + 1) == Some(&10);
        chars += 1 + u32::from(newline);
        native += 1;
        if native <= a as usize {
            lo = chars;
        }
        i += 1 + usize::from(paired);
    }
    (native == b && i == v.len()).then_some((lo, chars))
}

pub fn selection(h: H) -> (u32, u32) {
    let r = range(h);
    if r.b == 0 { return (0, 0); }
    if is_plain(h) {
        if let Some(p) = plain_prefix_to_session(h, (r.a.max(0) as u32, r.b.max(0) as u32)) {
            return p;
        }
    }
    convert(
        &read(h).unwrap_or_default(),
        (r.a.max(0) as u32, r.b.max(0) as u32),
        true,
    )
}
pub fn select(h: H, a: u32, b: u32) {
    if b == 0 { set(h, 0, 0); return; }
    let (a, b) = convert(&read(h).unwrap_or_default(), (a, b), false);
    set(h, a as _, b as _);
}
pub fn paste(h: H) {
    send(h, USER + 64, 13, 0);
} // EM_PASTESPECIAL: CF_UNICODETEXT, never RTF or embedded objects.
pub fn init(h: H, s: &str) -> bool {
    if s.len() > LIMIT || s.starts_with("{\\rtf") || s.starts_with("{\\urtf") {
        return false;
    }
    send(h, USER + 53, 0, 0x7fff_ffe); // EM_EXLIMITTEXT
    send(h, USER + 275, 0x44, 0x44); // SES_EX_NOTABLE | SES_EX_NOMATH
    send(h, USER + 69, 0, 1);
    if !s.is_empty() {
        send(h, EM_REPLACESEL, 0, wide(s).as_ptr() as _);
    }
    send(h, 0xcd, 0, 0);
    send(h, EM_SETMODIFY, 0, 0); // clean initial Undo
    read(h).as_deref() == Some(s)
}
// Suspend native undo *only* for pure formatting. User edits before and after
// a paint must remain undoable. A missing TOM implementation fails closed.
struct UndoPause(H);
impl UndoPause {
    unsafe fn slot(object: H, index: usize) -> H {
        let vt = *(object as *const *const H);
        *vt.add(index)
    }
    unsafe fn release(h: H) {
        let f: unsafe extern "system" fn(H) -> u32 = std::mem::transmute(Self::slot(h, 2));
        f(h);
    }
    unsafe fn undo(h: H, n: i32) -> i32 {
        let f: unsafe extern "system" fn(H, i32, *mut i32) -> i32 =
            std::mem::transmute(Self::slot(h, 22));
        let mut count = 0;
        f(h, n, &mut count)
    }
    fn document(h: H) -> Option<H> {
        unsafe {
            let mut ole: H = null_mut();
            send(h, USER + 60, 0, &mut ole as *mut _ as _);
            if ole.is_null() {
                return None;
            }
            let iid = [0x8cc497c0u32, 0x11cea1df, 0xaa009880, 0x5dbe4700];
            let qi: unsafe extern "system" fn(H, *const u32, *mut H) -> i32 =
                std::mem::transmute(Self::slot(ole, 0));
            let mut doc: H = NIL;
            let hr = qi(ole, iid.as_ptr(), &mut doc);
            Self::release(ole);
            if hr < 0 || doc.is_null() {
                return None;
            }
            Some(doc)
        }
    }
    fn pause(h: H) -> Option<Self> {
        let doc = Self::document(h)?;
        unsafe {
            if Self::undo(doc, -9999995) < 0 {
                Self::release(doc);
                return None;
            }
        }
        Some(Self(doc))
    }
}
impl Drop for UndoPause {
    fn drop(&mut self) {
        unsafe {
            Self::undo(self.0, -9999994);
            Self::release(self.0);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    a: i32,
    b: i32,
    mask: u32,
    scale: i32,
}
fn span(v: &mut Vec<Span>, a: i32, b: i32, mask: u32, scale: i32) {
    if b > a && v.len() < 2400 {
        v.push(Span { a, b, mask, scale })
    }
}
fn marker(v: &mut Vec<Span>, a: i32, b: i32) {
    span(v, a, b, C_HIDDEN, 0)
}

// Inline delimiters are paired within their paragraph. Unsupported or
// unbalanced Markdown remains visible verbatim rather than being rewritten.
fn spans(s: &str) -> Vec<Span> {
    let mut out = vec![];
    let mut base = 0;
    let mut codeblock = false;
    for row in s.split("\r\n") {
        if out.len() >= 2400 {
            break;
        }
        let u: Vec<u16> = row.encode_utf16().collect();
        let end = base + u.len() as i32;
        if row.starts_with("```") {
            codeblock = !codeblock;
            span(&mut out, base, end, C_COLOR | C_FACE, 0);
            base = end + 1;
            continue;
        }
        if codeblock {
            span(&mut out, base, end, C_COLOR | C_FACE, 0);
            base = end + 1;
            continue;
        }
        let hashes = row.bytes().take_while(|&c| c == 35).count();
        let mut i = 0;
        if (1..=6).contains(&hashes) && u.get(hashes) == Some(&32) && u.len() > hashes + 1 {
            i = hashes + 1;
            marker(&mut out, base, base + i as i32);
            span(
                &mut out,
                base + i as i32,
                end,
                C_BOLD | C_SIZE,
                [170, 150, 132, 120, 112, 105][hashes - 1],
            );
        } else if row.starts_with("> ") {
            span(&mut out, base, end, C_ITALIC | C_COLOR, 0);
        } else if row.starts_with("- [x] ") {
            span(&mut out, base + 6, end, C_STRIKE, 0)
        }
        let mut open = [None; 7];
        let mut possible_link = true;
        while i < u.len() && out.len() < 2400 {
            let a = base + i as i32;
            let ch = u[i];
            if ch == 92 {
                i += 2;
                continue;
            }
            if ch == 96 {
                if let Some(j) = u[i + 1..].iter().position(|&n| n == 96) {
                    if j > 0 {
                        marker(&mut out, a, a + 1);
                        span(&mut out, a + 1, a + 1 + j as i32, C_FACE | C_COLOR, 0);
                        marker(&mut out, a + 1 + j as i32, a + 2 + j as i32)
                    }
                    i += 2 + j;
                    continue;
                }
            }
            if ch == 91 && possible_link {
                if let Some(mid) = u[i + 1..].windows(2).position(|p| p == [93, 40]) {
                    let href = i + mid + 3;
                    if mid > 0 {
                        if let Some(end_link) = u[href..].iter().position(|&n| n == 41) {
                            marker(
                                &mut out,
                                if i > 0 && u[i - 1] == 33 { a - 1 } else { a },
                                a + 1,
                            );
                            span(&mut out, a + 1, a + 1 + mid as i32, C_UNDER | C_COLOR, 0);
                            marker(
                                &mut out,
                                a + 1 + mid as i32,
                                base + (href + end_link + 1) as i32,
                            );
                            i = href + end_link + 1;
                            continue;
                        } else {
                            possible_link = false;
                        }
                    }
                } else {
                    // No suffix can contain a valid link. Avoid quadratic rescans on
                    // a pasted paragraph full of literal '[' characters.
                    possible_link = false;
                }
            }
            let double = u.get(i + 1) == Some(&ch);
            let triple = double && u.get(i + 2) == Some(&ch);
            let (slot, width, style) = match (ch, double, triple) {
                (42, _, true) => (5, 3, C_BOLD | C_ITALIC),
                (95, _, true) => (6, 3, C_BOLD | C_ITALIC),
                (42, true, _) => (0, 2, C_BOLD),
                (42, false, _) => (1, 1, C_ITALIC),
                (95, true, _) => (2, 2, C_BOLD),
                (95, false, _) => (3, 1, C_ITALIC),
                (126, true, _) => (4, 2, C_STRIKE),
                _ => {
                    i += 1;
                    continue;
                }
            };
            let before = i > 0 && u[i - 1] > 32;
            let after = u.get(i + width).is_some_and(|c| *c > 32);
            if ch == 95
                && before
                && after
                && u[i - 1] < 128
                && (u[i - 1] as u8).is_ascii_alphanumeric()
            {
                i += width;
                continue;
            }
            if let Some(o) = open[slot] {
                let start = o + width as i32;
                if before && start < a {
                    marker(&mut out, o, start);
                    span(&mut out, start, a, style, 0);
                    marker(&mut out, a, a + width as i32);
                    open[slot] = None;
                }
            } else if after {
                open[slot] = Some(a)
            }
            i += width;
        }
        base = end + 1;
    }
    out
}
pub struct Style<'a> {
    pub face: &'a str,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub fg: u32,
    pub bg: u32,
    pub dark: bool,
}
/// Strip only delimiters that the preview would actually style. Keep literal
/// math, snake_case, URLs, escaped symbols, and the contents of code intact.
pub fn clear_emphasis(row: &str, result: &mut String) {
    let mut spans = spans(row);
    spans.retain(|p| p.mask == C_HIDDEN);
    if spans.is_empty() {
        result.push_str(row);
        return;
    }
    spans.sort_unstable_by_key(|p| p.a);
    let units = row.encode_utf16().collect::<Vec<_>>();
    let mut pos = 0;
    for span in spans {
        let a = span.a as usize;
        let b = span.b as usize;
        if a >= pos && b <= units.len() && units[a..b].iter().all(|&c| matches!(c, 42 | 95 | 126)) {
            result.push_str(&String::from_utf16_lossy(&units[pos..a]));
            pos = b;
        }
    }
    result.push_str(&String::from_utf16_lossy(&units[pos..]));
}
pub fn style(h: H, s: &str, p: Style<'_>) -> bool {
    let Some(_pause) = UndoPause::pause(h) else {
        return false;
    };
    let all = if s.len() <= LIMIT { spans(s) } else { vec![] };
    let modified = send(h, EM_GETMODIFY, 0, 0);
    let r = range(h);
    let mut point = Point::default();
    send(h, USER + 221, 0, &mut point as *mut _ as _);
    let shown = unsafe { IsWindowVisible(h) != 0 };
    if shown {
        send(h, 11, 0, 0);
    }
    let mask = send(h, USER + 59, 0, 0);
    send(h, USER + 69, 0, 0);
    send(h, USER + 67, 0, p.bg as _);
    let mut base = Format::new(
        C_SIZE | C_BOLD | C_ITALIC | C_COLOR | C_UNDER | C_STRIKE | C_HIDDEN,
        (p.bold as u32) | ((p.italic as u32) << 1),
    );
    base.font(p.face);
    base.height = p.size;
    base.color = p.fg;
    let fmt = |flag: usize, f: &Format| send(h, USER + 68, flag | 0x20, f as *const _ as _);
    let ok = fmt(4, &base) != 0;
    for segment in all {
        set(h, segment.a, segment.b);
        let mut f = Format::new(segment.mask, segment.mask & 0x10f);
        if segment.mask & C_FACE != 0 {
            f.font("Consolas")
        }
        if segment.mask & C_COLOR != 0 {
            f.color = if p.dark { 0xffcc60 } else { 0xb35e00 }
        }
        if segment.scale != 0 {
            f.height = p.size * segment.scale / 100
        }
        fmt(1, &f);
    }
    set(h, r.a, r.b);
    if r.a == r.b {
        // Don't inherit CFE_HIDDEN if the caret is just after syntax markers.
        let clear = Format::new(C_HIDDEN, 0);
        fmt(1, &clear);
    }
    send(h, USER + 222, 0, &point as *const _ as _);
    send(h, EM_SETMODIFY, modified as usize, 0);
    send(h, USER + 69, 0, mask);
    if shown {
        send(h, 11, 1, 0);
        redraw(h)
    }
    ok
}
pub fn active(h: H) -> u32 {
    let mut f = Format::new(0, 0);
    send(h, USER + 58, 1, &mut f as *mut _ as _);
    let e = f.mask & f.effects;
    e & 3 | ((e & 8) >> 1)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn create_test() -> H {
        assert!(available());
        let h = create(
            0,
            CLASS,
            "",
            0x80000004 | 0x1000,
            Rc {
                l: 0,
                t: 0,
                r: 600,
                b: 400,
            },
            NIL,
            0,
        );
        assert!(!h.is_null());
        assert!(is_rich(h));
        h
    }
    fn demo() -> Style<'static> {
        Style {
            face: "Segoe UI",
            size: 240,
            bold: false,
            italic: false,
            fg: 0xffffff,
            bg: 0x272727,
            dark: true,
        }
    }
    #[test]
    fn actual_markdown_fonts_use_the_text_preference_and_a_mono_code_span() {
        let text = "# Заголовок\r\nОбычный `код`";
        let prefs = crate::settings::Prefs::default();
        for (face, size, italic) in [
            (prefs.face.as_str(), prefs.size, false),
            ("Courier New", 16, true),
        ] {
            let h = create_test();
            assert!(init(h, text));
            assert!(style(
                h,
                text,
                Style {
                    face,
                    size: size * 20,
                    italic,
                    ..demo()
                },
            ));
            let measure = |word: &str| {
                let before = text.split_once(word).unwrap().0;
                let start =
                    before.encode_utf16().count() as i32 - before.matches('\r').count() as i32;
                set(h, start, start + 1);
                let mut f = Format::new(0, 0);
                send(h, USER + 58, 1, &mut f as *mut _ as _);
                let length = f.face.iter().position(|&u| u == 0).unwrap();
                (
                    String::from_utf16_lossy(&f.face[..length]),
                    f.height,
                    f.effects & 3,
                )
            };
            let heading = measure("Заголовок");
            let body = measure("Обычный");
            let code = measure("код");
            let i = if italic { C_ITALIC } else { 0 };
            assert_eq!(heading, (face.to_string(), size * 34, C_BOLD | i));
            assert_eq!(body, (face.to_string(), size * 20, i));
            assert_eq!(code, ("Consolas".to_string(), size * 20, i));
            assert_eq!(read(h).as_deref(), Some(text));
            unsafe {
                DestroyWindow(h);
            }
        }
    }

    #[test]
    fn unclosed_links_and_literal_symbols() {
        assert!(spans(&"[".repeat(250000)).is_empty());
        assert!(spans(&format!("{}a](unfinished", "[".repeat(250000))).is_empty());
        let row = "🌿 **Привет**, *word* ~~нет~~ a_b_c 2 * 3 * 4 `*code*` [a](https://t.win/w_q_1)";
        let mut out = String::new();
        clear_emphasis(row, &mut out);
        assert_eq!(
            out,
            "🌿 Привет, word нет a_b_c 2 * 3 * 4 `*code*` [a](https://t.win/w_q_1)"
        );
    }
    #[test]
    fn marker_conversion() {
        let s = "a\r\n🌍 b\r\nz";
        let pos = [(0, 0), (1, 1), (2, 3), (4, 5), (6, 7), (7, 9), (8, 10)];
        for (native, source) in pos {
            assert_eq!(convert(s, (native, native), true), (source, source));
            assert_eq!(convert(s, (source, source), false), (native, native))
        }
        let spans = spans("# Море\r\n🙂 **мир** ~~раз~~ [a](b)");
        assert!(spans.contains(&Span {
            a: 10,
            b: 12,
            mask: C_HIDDEN,
            scale: 0
        }));
        assert!(spans.iter().any(|x| x.mask == C_STRIKE));
        assert!(spans.iter().any(|x| x.mask == C_UNDER | C_COLOR))
    }
    #[test]
    fn win32_undo_and_syntax() {
        let h = create_test();
        let s = "# Title\r\nПривет **мир**\r\n🌿 ~~abc~~ [x](y)\r\n";
        assert!(init(h, s), "RichEdit {:?}", read(h));
        assert_eq!(read(h).as_deref(), Some(s));
        let mid = s.split("мир").next().unwrap().encode_utf16().count() as u32;
        select(h, mid, mid + 3);
        assert!(style(h, s, demo()), "RichEdit TOM/drawing unavailable");
        assert_eq!(read(h).as_deref(), Some(s));
        assert_eq!(selection(h), (mid, mid + 3));
        assert_ne!(active(h) & 1, 0);
        assert_eq!(
            send(h, EM_CANUNDO, 0, 0),
            0,
            "styling should not add an undo step"
        );
        replace(h, "земля");
        let next = s.replace("мир", "земля");
        assert_eq!(read(h).as_deref(), Some(next.as_str()));
        assert!(style(h, &next, demo()));
        assert_ne!(send(h, EM_UNDO, 0, 0), 0);
        assert_eq!(read(h).as_deref(), Some(s));
        assert!(style(h, s, demo()));
        assert_eq!(read(h).as_deref(), Some(s));
        unsafe {
            DestroyWindow(h);
        }
    }
}
