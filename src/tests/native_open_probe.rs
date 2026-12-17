//! Win32-only, synthetic native editor A/B. NOT part of folio's executable.
//! Runs only on an authorized Windows GUI session. Never reads real documents.
#![allow(dead_code)]
mod open_fixtures;
use std::{ffi::c_void, io::Write, ptr, time::Instant};
type H = *mut c_void;

#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(context: H) -> i32;
    fn GetDpiForWindow(window: H) -> u32;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        text: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: H,
        menu: H,
        instance: H,
        param: H,
    ) -> H;
    fn DestroyWindow(window: H) -> i32;
    fn SetWindowTextW(window: H, text: *const u16) -> i32;
    fn GetWindowTextLengthW(window: H) -> i32;
    fn GetWindowTextW(window: H, text: *mut u16, cap: i32) -> i32;
    fn ShowWindow(window: H, command: i32) -> i32;
    fn RedrawWindow(window: H, rect: H, region: H, flags: u32) -> i32;
    fn SetWindowPos(
        window: H,
        after: H,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn SendMessageW(window: H, message: u32, w: usize, l: isize) -> isize;
}
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(path: *const u16, file: H, flags: u32) -> H;
    fn GetModuleHandleW(name: *const u16) -> H;
    fn GetCurrentProcess() -> H;
    fn K32GetProcessMemoryInfo(process: H, counts: *mut Memory, bytes: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        output: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> H;
    fn DeleteObject(object: H) -> i32;
}

const NIL: H = ptr::null_mut();
const WM_SETFONT: u32 = 0x30;
const WM_CHAR: u32 = 0x102;
const EM_GETSEL: u32 = 0xb0;
const EM_SETSEL: u32 = 0xb1;
const EM_SCROLLCARET: u32 = 0xb7;
const EM_SETMODIFY: u32 = 0xb9;
const EM_LIMITTEXT: u32 = 0xc5;
const EM_CANUNDO: u32 = 0xc6;
const EM_UNDO: u32 = 0xc7;
const EM_GETFIRSTVISIBLELINE: u32 = 0xce;
const EM_SETMARGINS: u32 = 0xd3;
const WM_USER: u32 = 0x400;
const EM_EXGETSEL: u32 = WM_USER + 52;
const EM_EXLIMITTEXT: u32 = WM_USER + 53;
const EM_EXSETSEL: u32 = WM_USER + 55;
const EM_STREAMIN: u32 = WM_USER + 73;
const EM_GETTEXTEX: u32 = WM_USER + 94;
const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95;
const EM_SETTEXTMODE: u32 = WM_USER + 89;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    Edit,
    Rich,
}
#[repr(C, packed(4))]
struct Stream {
    cookie: usize,
    error: u32,
    callback: unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32,
}
struct Feed<'a> {
    units: &'a [u16],
    offset: usize,
}
unsafe extern "system" fn feed(cookie: usize, dst: *mut u8, cap: i32, copied: *mut i32) -> u32 {
    // SAFETY: synchronous EM_STREAMIN; cookie owns a valid live Feed for this
    // entire call. RichEdit supplies writable storage and byte capacity.
    let state = &mut *(cookie as *mut Feed<'_>);
    let n = (cap.max(0) as usize / 2).min(state.units.len() - state.offset);
    if n != 0 {
        ptr::copy_nonoverlapping(state.units.as_ptr().add(state.offset).cast(), dst, n * 2);
    }
    *copied = (n * 2) as i32;
    state.offset += n;
    0
}

#[repr(C, packed(4))]
struct Text {
    bytes: u32,
    flags: u32,
    page: u32,
    fallback: *const u8,
    substituted: *mut i32,
}
const _: () = assert!(std::mem::size_of::<Stream>() == 20 && std::mem::size_of::<Text>() == 28);
#[repr(C)]
struct Len {
    flags: u32,
    page: u32,
}
#[repr(C)]
#[derive(Default, PartialEq, Eq, Debug)]
struct Range(i32, i32);

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Memory {
    bytes: u32,
    faults: u32,
    peak_ws: usize,
    ws: usize,
    peak_paged: usize,
    paged: usize,
    peak_np: usize,
    np: usize,
    page: usize,
    peak_page: usize,
    private: usize,
    private_ws: usize,
    shared: u64,
}
fn memory() -> Memory {
    let mut m = Memory {
        bytes: std::mem::size_of::<Memory>() as u32,
        ..Default::default()
    };
    unsafe {
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.bytes) == 0 {
            m.bytes -= 16; // fallback to PROCESS_MEMORY_COUNTERS_EX (no private WS).
            assert_ne!(
                K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.bytes),
                0
            );
            m.private_ws = 0;
        }
    }
    m
}
fn memory_line(label: &str, zero: Memory) {
    let m = memory();
    println!(
        "memory phase={label} WS={} private_WS={} private_bytes={} delta_WS={} delta_private_bytes={}",
        m.ws, m.private_ws, m.private, m.ws as i64 - zero.ws as i64, m.private as i64 - zero.private as i64
    );
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn measure<T>(label: &str, f: impl FnOnce() -> T) -> T {
    // A watchdog still gets the last started phase even if the native call hangs.
    println!("start {label}");
    std::io::stdout().flush().unwrap();
    let at = Instant::now();
    let v = f();
    let ms = at.elapsed().as_secs_f64() * 1000.;
    println!("done {label} ms={ms:.3}");
    v
}

unsafe fn create(class: &[u16], ex: u32, style: u32, w: i32, h: i32, owner: H) -> H {
    let win = CreateWindowExW(
        ex,
        class.as_ptr(),
        NIL.cast(),
        style,
        24,
        24,
        w,
        h,
        owner,
        NIL,
        GetModuleHandleW(ptr::null()),
        NIL,
    );
    assert!(
        !win.is_null(),
        "CreateWindowExW: {}",
        std::io::Error::last_os_error()
    );
    win
}
unsafe fn store(engine: Engine, h: H, units: &[u16]) {
    assert_eq!(units.last(), Some(&0));
    match engine {
        Engine::Edit => assert_ne!(SetWindowTextW(h, units.as_ptr()), 0),
        Engine::Rich => {
            let mut feeder = Feed {
                units: &units[..units.len() - 1],
                offset: 0,
            };
            let mut stream = Stream {
                cookie: (&mut feeder as *mut Feed<'_>) as usize,
                error: 0,
                callback: feed,
            };
            SendMessageW(
                h,
                EM_STREAMIN,
                0x0011, /* SF_TEXT | SF_UNICODE */
                (&mut stream as *mut Stream) as isize,
            );
            assert_eq!(stream.error, 0);
            assert_eq!(
                feeder.offset,
                feeder.units.len(),
                "complete native source stream"
            );
        }
    }
}
unsafe fn len(engine: Engine, h: H) -> usize {
    match engine {
        Engine::Edit => GetWindowTextLengthW(h).try_into().unwrap(),
        Engine::Rich => {
            let len = Len {
                flags: 1 | 2 | 8,
                page: 1200,
            }; // USECRLF | PRECISE | NUMCHARS.
            SendMessageW(h, EM_GETTEXTLENGTHEX, (&len as *const Len) as usize, 0)
                .try_into()
                .unwrap()
        }
    }
}
unsafe fn read(engine: Engine, h: H, known: usize) -> Vec<u16> {
    let mut v = vec![0u16; known + 1];
    let used = match engine {
        Engine::Edit => GetWindowTextW(h, v.as_mut_ptr(), v.len() as i32) as isize,
        Engine::Rich => {
            let descr = Text {
                bytes: (v.len() * 2) as u32,
                flags: 1, // GT_USECRLF, not GT_SELECTION
                page: 1200,
                fallback: ptr::null(),
                substituted: ptr::null_mut(),
            };
            SendMessageW(
                h,
                EM_GETTEXTEX,
                (&descr as *const Text) as usize,
                v.as_mut_ptr() as isize,
            )
        }
    };
    assert_eq!(used as usize, known);
    v.truncate(known);
    v
}
unsafe fn selection(engine: Engine, h: H, caret: i32) {
    let set = Range(caret, caret);
    let mut out = Range::default();
    match engine {
        Engine::Edit => {
            SendMessageW(h, EM_SETSEL, caret as usize, caret as isize);
            SendMessageW(
                h,
                EM_GETSEL,
                (&mut out.0) as *mut i32 as usize,
                (&mut out.1) as *mut i32 as isize,
            );
        }
        Engine::Rich => {
            SendMessageW(h, EM_EXSETSEL, 0, (&set as *const Range) as isize);
            SendMessageW(h, EM_EXGETSEL, 0, (&mut out as *mut Range) as isize);
        }
    }
    assert_eq!(out, set, "32-bit native selection");
}

fn main() {
    let mut c = std::env::args().skip(1);
    let engine = match c.next().as_deref() {
        Some("edit") => Engine::Edit,
        Some("rich") => Engine::Rich,
        _ => panic!("native-open-probe edit|rich [bytes] [rows|paragraphs|unbroken] [wrap|nowrap] [utf8|utf16] [late-size]"),
    };
    let size = c
        .next()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(5 * 1024 * 1024);
    assert!((300_000..=128 * 1024 * 1024).contains(&size) && size % 2 == 0);
    let shape = c.next().unwrap_or_else(|| "unbroken".into());
    assert!(open_fixtures::STYLES.contains(&shape.as_str()));
    let wrap = c.next().is_none_or(|s| {
        assert!(matches!(s.as_str(), "wrap" | "nowrap"));
        s == "wrap"
    });
    let utf16 = c.next().is_some_and(|s| {
        assert!(matches!(s.as_str(), "utf8" | "utf16"));
        s == "utf16"
    });
    let late = c.next().is_some_and(|s| s == "late-size");
    let visible = std::env::var_os("FOLIO_BENCH_VM_DISPLAY").is_some();
    let (src, raw) = open_fixtures::fixture(size, &shape, utf16);
    drop(raw);
    let mut native = wide(&src);
    let normalized_units = native.len() - 1;
    let internal_units = normalized_units
        - if engine == Engine::Rich {
            src.bytes().filter(|&i| i == b'\n').count()
        } else {
            0
        };
    drop(src);
    println!("engine={engine:?} bytes={size} shape={shape} wrap={wrap} utf16_source={utf16} late_size={late} visible={visible}");
    let base = memory();
    memory_line("fixture-ready", base);

    unsafe {
        SetProcessDpiAwarenessContext(-4isize as H);
        if engine == Engine::Rich {
            let dll = measure("load-system-msftedit", || {
                LoadLibraryExW(wide("msftedit.dll").as_ptr(), NIL, 0x0800)
            });
            assert!(!dll.is_null(), "system RichEdit unavailable");
        }
        let top = measure("create-host", || {
            create(&wide("STATIC"), 0x08000080, 0x02cf0000, 1040, 680, NIL)
        });
        let dpi = GetDpiForWindow(top).max(96);
        let style = 0x40000000
            | 0x04000000
            | 0x00010000
            | 0x00200000
            | 0x0004
            | 0x0040
            | 0x0100
            | 0x1000
            | if wrap { 0 } else { 0x00100080 };
        let class = wide(if engine == Engine::Rich {
            "RICHEDIT50W"
        } else {
            "EDIT"
        });
        let font = measure("create-font", || {
            CreateFontW(
                -((11 * dpi as i32 + 36) / 72),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Consolas").as_ptr(),
            )
        });
        assert!(!font.is_null());
        let build = |synthetic: bool| {
            let (w, h) = if !synthetic && late {
                (600, 350)
            } else {
                (960, 600)
            };
            let new = create(&class, 0, style, w, h, top);
            SendMessageW(new, WM_SETFONT, font as usize, 0);
            let gap = ((16 * dpi + 48) / 96) as isize;
            SendMessageW(new, EM_SETMARGINS, 3, gap | (gap << 16));
            if engine == Engine::Rich {
                assert_eq!(SendMessageW(new, EM_SETTEXTMODE, 1 | 8 | 32, 0), 0); // Plain, multilevel, Unicode.
                SendMessageW(new, EM_EXLIMITTEXT, 0, 0x7ffffffe);
            } else {
                SendMessageW(new, EM_LIMITTEXT, 0x7fff_fffe, 0);
            }
            new
        };
        // Small exact literal test; a plain editor must never parse an RTF prefix.
        let literal = wide("{\\rtf1 literal} 😀\r\n末");
        let control = build(true);
        store(engine, control, &literal);
        assert_eq!(
            read(engine, control, literal.len() - 1),
            literal[..literal.len() - 1]
        );
        assert_ne!(DestroyWindow(control), 0);
        let edit = measure("create-native-control", || build(false));
        measure("native-set-entire-text", || store(engine, edit, &native));
        measure("check-native-length", || {
            assert_eq!(len(engine, edit), normalized_units);
        });
        SendMessageW(edit, EM_SETMODIFY, 0, 0);
        memory_line("text-committed", base);
        if late {
            measure("resize-after-text", || {
                assert_ne!(SetWindowPos(edit, NIL, 0, 0, 960, 600, 0x16), 0)
            });
        }
        if visible {
            measure("show-and-force-paint", || {
                ShowWindow(top, 4);
                ShowWindow(edit, 5);
                assert_ne!(RedrawWindow(edit, NIL, NIL, 0x0101), 0);
            });
        }
        measure("first-native-input", || {
            selection(engine, edit, 0);
            SendMessageW(edit, WM_CHAR, 'Q' as usize, 1);
        });
        // Exact content checks happen after the timing. Do not count a quick
        // return from WM_CHAR as accepted input without the full round trip.
        let observed = read(engine, edit, normalized_units + 1);
        assert_eq!(observed[0], 'Q' as u16);
        assert!(
            observed[1..] == native[..normalized_units],
            "complete document read-back"
        );
        drop(observed);
        measure("native-undo", || {
            assert_ne!(SendMessageW(edit, EM_CANUNDO, 0, 0), 0);
            assert_ne!(SendMessageW(edit, EM_UNDO, 0, 0), 0);
        });
        assert_eq!(len(engine, edit), normalized_units);
        let first_visible = measure("caret-to-document-end", || {
            selection(engine, edit, internal_units as i32);
            SendMessageW(edit, EM_SCROLLCARET, 0, 0);
            SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0)
        });
        println!("first-visible-line={first_visible}");
        native.pop();
        assert!(read(engine, edit, normalized_units) == native, "exact undo");
        memory_line("after-undo-and-readback", base);
        assert_ne!(DestroyWindow(top), 0);
        DeleteObject(font);
    }
    println!("PASS lossless plain text, edited once, undo, and large native caret");
}
