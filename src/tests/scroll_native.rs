//! Windows x64: characterize line/pixel control semantics without showing a window.
#![allow(dead_code, clashing_extern_declarations)]
#[path = "../src/rich.rs"]
mod rich;
#[path = "../src/win.rs"]
mod win;
mod ui {
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    impl Rect {
        pub fn width(&self) -> i32 {
            self.right - self.left
        }
        pub fn height(&self) -> i32 {
            self.bottom - self.top
        }
    }
}
use win::*;
#[repr(C)]
#[derive(Debug, Default)]
struct Info {
    size: u32,
    mask: u32,
    min: i32,
    max: i32,
    page: u32,
    pos: i32,
    track: i32,
}
#[link(name = "user32")]
extern "system" {
    fn GetScrollInfo(h: H, bar: i32, s: *mut Info) -> i32;
    fn SystemParametersInfoW(action: u32, b: u32, p: *mut i32, flags: u32) -> i32;
}
fn info(h: H) -> Info {
    let mut s = Info {
        size: std::mem::size_of::<Info>() as u32,
        mask: 23,
        ..Default::default()
    };
    unsafe {
        GetScrollInfo(h, 1, &mut s);
    }
    s
}
fn rect(h: H) -> Rc {
    let mut r = Rc::default();
    send(h, 0xb2, 0, &mut r as *mut _ as isize);
    r
}
fn y_at(h: H, i: usize) -> i32 {
    if rich::is_rich(h) {
        let mut p = Point::default();
        send(h, 0xd6, &mut p as *mut _ as usize, i as isize);
        p.y
    } else {
        y(send(h, 0xd6, i, 0))
    }
}
fn getscroll(h: H) -> Point {
    let mut p = Point::default();
    send(h, 0x4dd, 0, &mut p as *mut _ as _);
    p
}

#[link(name = "gdi32")]
extern "system" {
    fn GdiFlush() -> i32;
    fn CreateDIBSection(
        dc: H,
        bi: *const u32,
        usage: u32,
        bits: *mut H,
        section: H,
        offset: u32,
    ) -> H;
    fn SetViewportOrgEx(dc: H, x: i32, y: i32, old: *mut Point) -> i32;
}
unsafe fn test_paint(h: H) {
    let dc = CreateCompatibleDC(NIL);
    let mut bits = NIL;
    let b = [
        40u32,
        600,
        (-465i32) as u32,
        1 | (32 << 16),
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let bitmap = CreateDIBSection(dc, b.as_ptr(), 0, &mut bits, NIL, 0);
    assert!(!bitmap.is_null());
    let old = SelectObject(dc, bitmap);
    for dy in [0, 5, -8, 19] {
        std::ptr::write_bytes(bits.cast::<u32>(), 0x6e, 600 * 465);
        SetViewportOrgEx(dc, 0, dy, std::ptr::null_mut());
        send(h, 0x318, dc as _, 4);
        GdiFlush();
        let data = std::slice::from_raw_parts(bits.cast::<u32>(), 600 * 465);
        let rows: Vec<_> = data
            .chunks(600)
            .enumerate()
            .filter_map(|(i, p)| {
                if p.iter().any(|&c| c & 0xffffff < 0x666666) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        println!("print offset={dy}: first/last {:?} {:?} rows={} changed={} corner={:x} first sample={:x} end sample={:x}",rows.first(),rows.last(),rows.len(),data.iter().filter(|&&c|c!=0x6e6e6e6e).count(),data[0],data[40*600+32],data[410*600+32]);
    }
    let start = std::time::Instant::now();
    for _ in 0..100 {
        send(h, 0x318, dc as _, 4);
        GdiFlush();
    }
    println!("100x WM_PRINTCLIENT: {:?}", start.elapsed());
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
unsafe fn clock() {
    let l = LoadLibraryExW(wide("dcomp.dll").as_ptr(), NIL, 0x800);
    let p = GetProcAddress(l, b"DCompositionWaitForCompositorClock\0".as_ptr());
    if p.is_null() {
        return;
    }
    let f: unsafe extern "system" fn(u32, *const H, u32) -> u32 = std::mem::transmute(p);
    let mut now = std::time::Instant::now();
    for _ in 0..12 {
        let result = f(0, std::ptr::null(), 25);
        println!("DComp: 0x{result:x} {:?}", now.elapsed());
        now = std::time::Instant::now();
    }
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4isize as _);
        clock();
        for action in [104, 0x1042] {
            let mut v = 0;
            let ok = SystemParametersInfoW(action, 0, &mut v, 0);
            println!("sys {action:x}={v}, ok={ok}")
        }
        let r = Rc {
            l: 0,
            t: 0,
            r: 590,
            b: 415,
        };
        let parent = create(0, "STATIC", "", WS_POPUP, r, NIL, 0);
        assert!(!parent.is_null());
        let font = CreateFontIndirectW(&log_font("Consolas", 16, false, false));
        for mode in [false, true] {
            if mode {
                assert!(rich::available());
            }
            let h = create(
                0,
                if mode { rich::CLASS } else { "EDIT" },
                "",
                WS_CHILD | WS_VISIBLE | 0x04010000 | 0x00200000 | 0x1144,
                r,
                parent,
                100,
            );
            assert!(!h.is_null());
            send(h, WM_SETFONT, font as _, 0);
            send(h, EM_SETMARGINS, 3, 16 | (16 << 16));
            let s = (0..5000)
                .map(|i| format!("{i:04} Hello many words\r\n"))
                .collect::<String>();
            if mode {
                assert!(rich::init(h, &s))
            } else {
                assert!(set_text(h, &s))
            }
            send(h, EM_SETSEL, 0, 0);
            send(h, EM_SCROLLCARET, 0, 0);
            let base = rect(h);
            test_paint(h);
            println!(
                "mode={mode} rect={base:?} client={:?} info={:?} y={} y1={}",
                client(h),
                info(h),
                y_at(h, 0),
                y_at(h, send(h, 0xbb, 1, 0) as usize)
            );
            if !mode {
                for (dy, extra) in [
                    (0, 0),
                    (-2, 0),
                    (-6, 0),
                    (-11, 0),
                    (-15, 0),
                    (-18, 0),
                    (-18, 19),
                    (-2, 19),
                    (-4, 30),
                    (1, 0),
                    (4, 0),
                    (8, 0),
                    (14, 0),
                    (17, 0),
                    (0, 0),
                ] {
                    let r = Rc {
                        t: base.t + dy,
                        b: base.b + dy + extra,
                        ..base
                    };
                    send(h, 0xb4, 0, &r as *const _ as isize);
                    println!(
                        "dy={dy} extra={extra} => rect={:?} y={} y1={} page={}",
                        rect(h),
                        y_at(h, 0),
                        y_at(h, send(h, 0xbb, 1, 0) as usize),
                        info(h).page
                    );
                }
                let start = std::time::Instant::now();
                for i in 0..5 {
                    let dy = -(i % 10);
                    send(
                        h,
                        0xb4,
                        0,
                        &Rc {
                            t: base.t + dy,
                            b: base.b + dy,
                            ..base
                        } as *const _ as isize,
                    );
                }
                println!("5 SETRECTNP on {} chars: {:?}", s.len(), start.elapsed());
                send(h, 0xb4, 0, &base as *const _ as isize);
            } else {
                for _ in 0..75 {
                    send(h, 0x4de, 0, &Point { x: 0, y: 100000 } as *const _ as isize);
                }
                for y in [
                    1, 2, 4, 8, 15, 23, 30, 57, 100, 500, 10000, 60000, 65535, 65536, 73040, 80000,
                    100000, 0,
                ] {
                    let p = Point { x: 0, y };
                    send(h, 0x4de, 0, &p as *const _ as isize);
                    println!(
                        "pixel={y} get={} info={:?} first={} y0={}",
                        getscroll(h).y,
                        info(h),
                        send(h, 0xce, 0, 0),
                        y_at(h, 0)
                    )
                }
            }
            for step in [1, 3, 15000, -2, -30000] {
                send(h, 0xb6, 0, step);
                println!(
                    "step={step} {:?} get={} first={} y0={}",
                    info(h),
                    getscroll(h).y,
                    send(h, 0xce, 0, 0),
                    y_at(h, 0)
                )
            }
            DestroyWindow(h);
        }
        DestroyWindow(parent);
        DeleteObject(font);
    }
}
