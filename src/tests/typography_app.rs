//! Actual portable folio at the connected monitor's DPI, with synthetic profiles.
//! rustc --edition 2021 tests/typography_app.rs -o qa/typography-app.exe
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{env, fs, mem::zeroed};
use storage_gui::*;

#[repr(C)]
struct LogFont {
    height: i32,
    width: i32,
    angle: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strike: u8,
    charset: u8,
    out: u8,
    clip: u8,
    quality: u8,
    pitch: u8,
    face: [u16; 32],
}
#[repr(C)]
#[derive(Default)]
struct Size {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Default)]
struct Metrics {
    height: i32,
    ascent: i32,
    descent: i32,
    internal: i32,
    external: i32,
    avg: i32,
    max: i32,
    weight: i32,
    overhang: i32,
    aspect_x: i32,
    aspect_y: i32,
    first: u16,
    last: u16,
    default: u16,
    brk: u16,
    italic: u8,
    underline: u8,
    strike: u8,
    pitch: u8,
    charset: u8,
}
#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(kind: isize) -> i32;
    fn GetDpiForWindow(h: Hwnd) -> u32;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetObjectW(obj: isize, len: i32, data: *mut LogFont) -> i32;
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateFontIndirectW(f: *const LogFont) -> isize;
    fn SelectObject(dc: isize, obj: isize) -> isize;
    fn DeleteObject(obj: isize) -> i32;
    fn DeleteDC(dc: isize) -> i32;
    fn GetTextFaceW(dc: isize, n: i32, s: *mut u16) -> i32;
    fn GetTextMetricsW(dc: isize, m: *mut Metrics) -> i32;
    fn GetTextExtentPoint32W(dc: isize, text: *const u16, n: i32, out: *mut Size) -> i32;
}

const FIXTURE: &str = "Ёжик ЖФ Test\r\nВторая строка";
const PREFIX: &str = "Ёжик ЖФ";
fn position(app: &TestChild, edit: Hwnd, index: usize) -> (i32, i32) {
    let n = app.send(edit, 0xd6, index, 0) as u32;
    assert_ne!(n, u32::MAX, "no native character position");
    (n as i16 as i32, (n >> 16) as i16 as i32)
}
fn utf16(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|x| *x == 0).unwrap_or(s.len())])
}
fn plain(app: &TestChild, family: &str, points: i32, bold: bool, italic: bool) {
    let h = app.expect(FIXTURE);
    assert_eq!(h, app.active_class("EDIT"));
    let dpi = unsafe { GetDpiForWindow(app.main) };
    assert_eq!(dpi, 120, "reference monitor is Windows 125%");
    let cx = position(app, h, 0);
    let after = position(app, h, PREFIX.encode_utf16().count());
    let next = position(app, h, app.send(h, 0xbb, 1, 0));
    let (width, pitch) = (after.0 - cx.0, next.1 - cx.1);
    let height = -((points * dpi as i32 + 36) / 72);
    let weight = if bold { 700 } else { 400 };
    unsafe {
        assert_eq!(std::mem::size_of::<LogFont>(), 92);
        let mut lf: LogFont = zeroed();
        let font = app.send(h, 0x31, 0, 0) as isize; // WM_GETFONT on our test process only.
        assert_ne!(font, 0);
        let read = GetObjectW(font, 92, &mut lf);
        if read == 92 {
            assert_eq!(
                (utf16(&lf.face), lf.height, lf.weight, lf.italic),
                (family.to_string(), height, weight, italic as u8)
            );
        }
        // Width and line pitch come from the running child, independent of whether
        // Windows lets another process inspect the child's logical font handle.
        lf.height = height;
        lf.weight = weight;
        lf.italic = italic as u8;
        lf.charset = 1;
        lf.quality = 5;
        lf.face.fill(0);
        for (dst, u) in lf.face.iter_mut().zip(family.encode_utf16()) {
            *dst = u;
        }
        let dc = CreateCompatibleDC(0);
        assert_ne!(dc, 0);
        let f = CreateFontIndirectW(&lf);
        assert_ne!(f, 0);
        let old = SelectObject(dc, f);
        assert!(old != 0 && old != -1);
        let mut face = [0u16; 64];
        assert!(GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr()) > 0);
        assert_eq!(utf16(&face), family);
        let mut mm = Metrics::default();
        assert_ne!(GetTextMetricsW(dc, &mut mm), 0);
        assert_eq!((mm.weight, mm.italic != 0), (weight, italic));
        let u = wide(PREFIX);
        let mut s = Size::default();
        assert_ne!(
            GetTextExtentPoint32W(dc, u.as_ptr(), (u.len() - 1) as i32, &mut s),
            0
        );
        eprintln!("{family} {points}pt weight={weight} italic={italic} dpi={dpi}, font-handle-readable={} em={} native width/line={width}/{pitch}, GDI reference={}/{}", read == 92, -height, s.x, mm.height);
        assert!(
            (width - s.x).abs() <= 1,
            "real Cyrillic advance differs from selected font"
        );
        assert!(
            (pitch - mm.height).abs() <= 1,
            "real line pitch differs from selected font"
        );
        SelectObject(dc, old);
        DeleteObject(f);
        DeleteDC(dc);
    }
}
fn main() {
    let exe = fs::canonicalize(
        env::args_os()
            .nth(1)
            .expect("path to newly built folio.exe"),
    )
    .unwrap();
    assert!(exe.is_file());
    assert_ne!(unsafe { SetProcessDpiAwarenessContext(-4) }, 0);
    for custom in [false, true] {
        let profile = Profile::create();
        let p = profile.0.join("Разметка 🍏.md");
        fs::write(&p, FIXTURE).unwrap();
        if custom {
            fs::write(
                profile.0.join("settings.ini"),
                "face=Courier New\nsize=16\nbold=1\nitalic=1\n",
            )
            .unwrap();
        } else {
            assert!(!profile.0.join("settings.ini").exists());
        }
        for _ in 0..2 {
            let app = TestChild::launch(&exe, &profile.0, &[&p]);
            if custom {
                plain(&app, "Courier New", 16, true, true);
            } else {
                plain(&app, "Consolas", 11, false, false);
            }
            app.close();
            assert_eq!(fs::read_to_string(&p).unwrap(), FIXTURE);
            let prefs = fs::read_to_string(profile.0.join("settings.ini")).unwrap();
            for field in if custom {
                ["face=Courier New", "size=16", "bold=1", "italic=1"]
            } else {
                ["face=Consolas", "size=11", "bold=0", "italic=0"]
            } {
                assert!(
                    prefs.lines().any(|row| row == field),
                    "{field} did not persist"
                );
            }
        }
    }
}
