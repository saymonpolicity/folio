//! Snapshot only a hidden test process started here, not the desktop.
//! Build as a binary, not --test. Takes no external paths or window IDs.
#![cfg(not(test))]
#![allow(dead_code, unused_imports)]
#[path = "design.rs"]
mod fixture;
use fixture::Screen;
use std::os::windows::io::AsRawHandle;
#[repr(C)]
#[derive(Default, Debug)]
struct Counters {
    cb: u32,
    faults: u32,
    peak_ws: usize,
    ws: usize,
    peak_paged: usize,
    paged: usize,
    peak_np: usize,
    np: usize,
    pagefile: usize,
    peak_pagefile: usize,
    private: usize,
    private_ws: usize,
    shared: u64,
}
#[link(name = "kernel32")]
extern "system" {
    fn K32GetProcessMemoryInfo(h: H, info: *mut Counters, size: u32) -> i32;
    fn LoadLibraryExW(name: *const u16, file: H, flags: u32) -> H;
    fn GetProcAddress(module: H, name: *const u8) -> *mut c_void;
    fn FreeLibrary(module: H) -> i32;
}

use std::{
    ffi::c_void,
    fs,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
type H = isize;
type DC = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
#[derive(Default)]
struct Pt {
    x: i32,
    y: i32,
}
#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    fn FindWindowExW(parent: H, after: H, cls: *const u16, name: *const u16) -> H;
    fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    fn GetDlgCtrlID(h: H) -> i32;
    fn GetGuiResources(p: DC, t: u32) -> u32;
    fn GetWindowLongPtrW(h: H, index: i32) -> isize;
    fn IsWindowVisible(h: H) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32;
    fn SendMessageTimeoutW(
        h: H,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn PostMessageW(h: H, msg: u32, w: usize, l: isize) -> i32;
    fn GetClientRect(h: H, rc: *mut Rect) -> i32;
    fn GetWindowRect(h: H, rc: *mut Rect) -> i32;
    fn MonitorFromWindow(h: H, flags: u32) -> H;
    fn MapWindowPoints(from: H, to: H, points: *mut Pt, count: u32) -> i32;
    fn PrintWindow(h: H, dc: DC, flags: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn BitBlt(dest: DC, x: i32, y: i32, w: i32, h: i32, src: DC, sx: i32, sy: i32, op: u32) -> i32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
struct Probe {
    p: Child,
    main: H,
}
impl Probe {
    fn owns(&self, h: H) -> bool {
        let mut id = 0;
        h != 0 && unsafe { GetWindowThreadProcessId(h, &mut id) } != 0 && id == self.p.id()
    }
    fn find(&self, parent: H, kind: &str, cid: i32) -> H {
        assert!(parent == 0 || self.owns(parent));
        let name = wide(kind);
        let mut h = 0;
        loop {
            h = unsafe { FindWindowExW(parent, h, name.as_ptr(), null()) };
            if h == 0 {
                return 0;
            }
            if !self.owns(h) {
                continue;
            }
            if parent != 0
                && (unsafe { GetDlgCtrlID(h) } != cid
                    || unsafe { GetWindowLongPtrW(h, -16) } & 0x1000_0000 == 0)
            {
                continue;
            }
            return h;
        }
    }
    fn edit(&self) -> H {
        let h = self.find(self.main, "EDIT", 100);
        if h != 0 {
            h
        } else {
            self.find(self.main, "RICHEDIT50W", 100)
        }
    }
    fn guarded(&self, h: H) {
        assert!(
            self.owns(self.main) && self.owns(h),
            "Not an owned synthetic window"
        );
        assert_eq!(
            unsafe { IsWindowVisible(self.main) },
            0,
            "Refusing to touch a visible session"
        );
        assert_eq!(
            unsafe { IsWindowVisible(h) },
            0,
            "Refusing to touch a visible control"
        );
    }
    fn launch() -> Self {
        let dir = Path::new("tests")
            .join("design-preview")
            .canonicalize()
            .unwrap();
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(dir, root.join("tests").join("design-preview"));
        let exe = dir.join("folio.exe");
        assert_eq!(exe.canonicalize().unwrap(), exe);
        let run = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let profile = dir.join(format!("profile-{run}"));
        fs::create_dir(&profile).unwrap();
        let p = Command::new(exe)
            .current_dir(&profile)
            .env("FOLIO_PROFILE", &profile)
            .show_window(0)
            .spawn()
            .unwrap();
        let mut out = Self { p, main: 0 };
        let start = Instant::now();
        loop {
            assert!(out.p.try_wait().unwrap().is_none(), "Test process exited");
            let h = out.find(0, "folio.Window.v1", 0);
            if h != 0 {
                out.main = h;
                if out.edit() != 0 {
                    out.guarded(h);
                    break;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(8), "No editor");
            sleep(Duration::from_millis(15));
        }
        println!(
            "SW_HIDE, isolated pid={}, actual DPI={}",
            out.p.id(),
            unsafe { GetDpiForWindow(out.main) }
        );
        out
    }
    fn send(&self, h: H, msg: u32, w: usize, l: isize) -> usize {
        self.guarded(h);
        let mut out = 0;
        assert_ne!(
            unsafe { SendMessageTimeoutW(h, msg, w, l, 3, 2700, &mut out) },
            0,
            "timeout {msg:x}"
        );
        out
    }
    fn cmd(&self, id: usize) {
        self.send(self.main, 0x111, id, 0);
    }
    fn insert(&self, text: &str) {
        let input = wide(text);
        let h = self.edit();
        self.send(h, 0xb1, 0, -1);
        self.send(h, 0xc2, 1, input.as_ptr() as isize);
        assert_eq!(self.send(h, 0xe, 0, 0), input.len() - 1);
        self.send(h, 0xb1, 0, 0);
        self.send(self.main, 0x8005, 0, 0); // Same WM_REFRESH posted by real caret changes.
    }
    fn assert_source(&self, text: &str) {
        let h = self.find(self.main, "EDIT", 100);
        assert_ne!(h, 0);
        let expected = wide(text);
        let mut got = vec![0u16; expected.len() + 1];
        let n = self.send(h, 0xD, got.len(), got.as_mut_ptr() as isize);
        assert_eq!(
            &got[..n],
            &expected[..expected.len() - 1],
            "Source changed on mode switch"
        );
    }
    fn size(&self, w: i32, h: i32) {
        self.guarded(self.main);
        let dpi = unsafe { GetDpiForWindow(self.main) } as i32;
        let px = |d| (d * dpi + 48) / 96;
        assert_ne!(
            unsafe { SetWindowPos(self.main, 0, 0, 0, px(w), px(h), 0x216) },
            0
        );
    }
    fn backdrop(&self) -> Option<i32> {
        assert!(self.owns(self.main));
        unsafe {
            let dll = LoadLibraryExW(wide("dwmapi.dll").as_ptr(), 0, 0x800);
            if dll == 0 {
                return None;
            }
            let address = GetProcAddress(dll, b"DwmGetWindowAttribute\0".as_ptr());
            let mut backdrop = -1;
            let result = if address.is_null() {
                None
            } else {
                let get: unsafe extern "system" fn(H, u32, *mut i32, u32) -> i32 =
                    std::mem::transmute(address);
                (get(self.main, 38, &mut backdrop, 4) == 0).then_some(backdrop)
            };
            FreeLibrary(dll);
            result
        }
    }
    fn capture(&self, h: H) -> Screen {
        self.guarded(h);
        let mut r = Rect::default();
        assert_ne!(unsafe { GetClientRect(h, &mut r) }, 0);
        assert!(r.right > 0 && r.bottom > 0 && r.right <= 4096 && r.bottom <= 3000);
        let mut screen = unsafe { Screen::new(r.right, r.bottom) };
        unsafe { screen.pixels() }.fill(0xffee00de);
        self.guarded(h);
        // PrintWindow can return success and a uniform surface for a hidden HWND.
        // Move our own hidden window OUTSIDE all monitors before enabling paint.
        // Keep SWP_NOACTIVATE and never operate on another process or the desktop.
        let mut old = Rect::default();
        assert_ne!(unsafe { GetWindowRect(h, &mut old) }, 0);
        let position = |x, y, flags| {
            assert!(self.owns(h));
            assert_ne!(unsafe { SetWindowPos(h, 0, x, y, 0, 0, 0x215 | flags) }, 0);
        };
        position(-30000, -30000, 0u32);
        assert_eq!(
            unsafe { MonitorFromWindow(h, 0) },
            0,
            "Window intersects a display"
        );
        position(-30000, -30000, 0x40u32);
        sleep(Duration::from_millis(70));
        assert!(self.owns(h));
        assert_eq!(
            unsafe { MonitorFromWindow(h, 0) },
            0,
            "Window changed position"
        );
        let ok = unsafe { PrintWindow(h, screen.dc, 1) };
        let changed = unsafe { screen.pixels() }.windows(2).any(|p| p[0] != p[1]);
        let full = if !changed {
            unsafe { PrintWindow(h, screen.dc, 3) }
        } else {
            0
        };
        if h == self.main {
            let backdrop = self.backdrop();
            let tlen = (unsafe { GetDpiForWindow(h) } as usize * 40 / 96) * r.right as usize;
            let stats = |buffer: &mut Screen| {
                let p = unsafe { buffer.pixels() };
                let title = &p[..tlen.min(p.len())];
                (
                    title.iter().filter(|&&c| c == 0).count(),
                    title.iter().filter(|&&c| c >> 24 == 255).count(),
                )
            };
            let (transparent, opaque) = stats(&mut screen);
            println!("  DWM backdrop={backdrop:?}, zero/opaque={transparent}/{opaque}");
            // This app's custom nonclient area has the same bounds as its client.
            // Probe PW_CLIENTONLY and full frame separately, with no cross-process HDC transfer.
            if old.right - old.left == r.right
                && old.bottom - old.top == r.bottom
                && transparent > 0
            {
                let mut all = unsafe { Screen::new(r.right, r.bottom) };
                unsafe { all.pixels() }.fill(0xffee00de);
                if unsafe { PrintWindow(h, all.dc, 0) } != 0 {
                    let (empty, solid) = stats(&mut all);
                    println!("  full frame PrintWindow zero/opaque={empty}/{solid}");
                    if empty == 0 && solid > 0 && !unsafe { all.pixels() }.contains(&0xffee00de) {
                        screen = all;
                    }
                }
            }
        }
        position(-30000, -30000, 0x80u32);
        self.guarded(h);
        position(old.left, old.top, 0u32);
        println!("  PrintWindow h={h:x} client={ok} alternate={full} content={changed}");
        screen
    }
    fn menu_layer(&self, out: &Screen, h: H) {
        self.guarded(h);
        let mut p = Pt::default();
        let s = self.capture(h);
        unsafe {
            MapWindowPoints(h, self.main, &mut p, 1);
        }
        println!("  popup at {},{} {}×{}", p.x, p.y, s.w, s.h);
        assert!(
            p.x >= 0 && p.y >= 0 && p.x + s.w <= out.w && p.y + s.h <= out.h,
            "Menu overflows preview"
        );

        assert_ne!(
            unsafe { BitBlt(out.dc, p.x, p.y, s.w, s.h, s.dc, 0, 0, 0x00cc0020) },
            0
        );
    }
    fn snapshot(&self, name: &str, is_settings: bool, menu: bool) -> Screen {
        // Permit the application's own finite transition to finish. No global input.
        sleep(Duration::from_millis(if is_settings { 550 } else { 260 }));
        self.send(self.main, 0, 0, 0);
        let mut result = self.capture(self.main);
        let edit = self.edit();
        assert_eq!(edit == 0, is_settings);
        // A hidden parent is printable; separate hidden EDIT handles are not.
        // Test the actual native PRF_CHILDREN path instead.
        if edit != 0 {
            self.guarded(edit);
        }
        let panel = self.find(self.main, "folio.Panel.v1", 102);
        if panel != 0 {
            self.guarded(panel);
        }
        if menu {
            self.guarded(self.main);
            self.cmd(40011); // hidden owner: popup.rs skips SetCapture and SWP_SHOWWINDOW.
            let popup = self.find(0, "folio.Popup.v1", 0);
            assert_ne!(popup, 0);
            self.menu_layer(&result, popup);
        }
        let (w, h) = (result.w, result.h);
        let pix = unsafe { result.pixels() };
        let left = pix.iter().filter(|&&n| n & 0xff_ffff == 0xee00de).count();
        let transitions = pix.windows(2).filter(|p| p[0] != p[1]).count();
        println!("{name}: {w}×{h}; adjacent differences={transitions}; unwritten={left}");
        unsafe {
            result.save(&format!("native-{name}"));
        }
        // Supplemental, post-PrintWindow observation; not an idle benchmark.
        let handle = self.p.as_raw_handle();
        let mut c = Counters {
            cb: std::mem::size_of::<Counters>() as u32,
            ..Default::default()
        };
        if unsafe { K32GetProcessMemoryInfo(handle as H, &mut c, c.cb) } != 0
            && c.private_ws > 0
            && c.private_ws <= c.ws
        {
            println!(
                "  after PrintWindow: private WS={}, private bytes={}, WS={}, GDI={}",
                c.private_ws,
                c.private,
                c.ws,
                unsafe { GetGuiResources(handle, 0) }
            );
        }
        assert!(transitions > 300, "Empty custom frame");
        assert_eq!(left, 0, "Unpainted pixels");
        result
    }
    // Contact sheet only: PrintWindow returns alpha, not the actual DWM material.
    // The original individual bitmaps are saved above, before this neutral backing.
    fn on_neutral(&self, mut src: Screen, dark: bool) -> Screen {
        self.guarded(self.main);
        let dpi = unsafe { GetDpiForWindow(self.main) } as i32;
        let title_len = (src.w * ((40 * dpi + 48) / 96).min(src.h)) as usize;
        for px in &mut unsafe { src.pixels() }[..title_len] {
            if *px == 0 {
                *px = if dark { 0xff202020 } else { 0xfff1f1f1 };
            }
        }
        src
    }
    fn check_spelling(&self, before: &mut Screen) {
        let w = before.w;
        let h = before.h;
        let title_px = ((40 * unsafe { GetDpiForWindow(self.main) } as i32 + 48) / 96) * w;
        self.cmd(40025);
        let mut switched = self.snapshot("spelling", true, false);
        assert_eq!((switched.w, switched.h), (w, h));
        let mut xmin = w;
        let mut xmax = 0;
        let mut ymin = h;
        let mut ymax = 0;
        let mut changed = 0;
        let orig = unsafe { before.pixels() };
        for (i, (&p, &q)) in orig
            .iter()
            .zip(unsafe { switched.pixels() }.iter())
            .enumerate()
            .skip(title_px as usize)
        {
            if p == q {
                continue;
            }
            changed += 1;
            let (x, y) = (i as i32 % w, i as i32 / w);
            xmin = xmin.min(x);
            xmax = xmax.max(x);
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
        println!("  spelling: {changed} changed pixels within {xmin},{ymin}–{xmax},{ymax}");
        self.cmd(40025);
        sleep(Duration::from_millis(540));
        let mut back = self.capture(self.main);
        assert_eq!((back.w, back.h), (w, h));
        let residual = orig
            .iter()
            .zip(unsafe { back.pixels() }.iter())
            .skip(title_px as usize)
            .filter(|(p, q)| p != q)
            .count();
        assert_eq!(residual, 0, "Switch failed to return to its original state");
        assert!(
            changed > 25
                && xmin > w / 3
                && ymin > h / 2
                && xmax - xmin < w / 4
                && ymax - ymin < h / 10,
            "Unexpected spelling toggle bounds"
        );
        println!("  spelling: returned exactly to default");
    }
    fn close(&mut self) {
        self.guarded(self.main);
        assert_ne!(unsafe { PostMessageW(self.main, 0x10, 0, 0) }, 0);
        for _ in 0..150 {
            if let Some(exit) = self.p.try_wait().unwrap() {
                assert!(exit.success());
                return;
            }
            sleep(Duration::from_millis(20));
        }
        panic!("Test instance did not close");
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        if matches!(self.p.try_wait(), Ok(None)) {
            // The owned process has only its generated profile and our artificial data.
            let _ = self.p.kill();
            let _ = self.p.wait();
        }
    }
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let mut app = Probe::launch();
    app.size(1010, 515);
    app.cmd(40019);
    app.insert("Маршрут на выходные\r\n\r\n09:30    Встретиться у набережной\r\n11:00    Доехать до парка\r\n13:15    Остановиться у озера\r\n\r\nВзять с собой: термос, карту и фотоаппарат.");
    app.snapshot("light", false, false);
    app.cmd(40001);
    app.insert("Утро в городе\r\n\r\nУлицы ещё пусты. В пекарне на углу\r\nуже горит свет.\r\n\r\nСегодня я выйду пораньше.");
    app.cmd(40020);
    app.cmd(40005);
    let simple = app.find(app.main, "folio.Panel.v1", 102);
    assert_ne!(simple, 0);
    assert_ne!(app.find(simple, "EDIT", 103), 0);
    assert_eq!(app.find(simple, "EDIT", 104), 0);
    app.snapshot("find", false, false);
    app.cmd(40006);
    let panel = app.find(app.main, "folio.Panel.v1", 102);
    assert_ne!(panel, 0);
    for (id, label) in [(103, "городе"), (104, "парке")] {
        let field = app.find(panel, "EDIT", id);
        assert_ne!(field, 0);
        app.send(field, 0xc, 0, wide(label).as_ptr() as isize);
    }
    let dark = app.snapshot("replace", false, false);
    app.cmd(40016);
    app.cmd(40019);
    app.cmd(40001);
    let md="# Заголовок\r\n\r\nОбычный текст, **жирный**, *курсив*, ~~отменено~~ и [ссылка](https://example.org).\r\n\r\n## Маршрут\r\n\r\n- Набережная\r\n- Сквер\r\n- Смотровая площадка";
    app.insert(md);
    assert_ne!(
        app.find(app.main, "EDIT", 100),
        0,
        "Plain text must be the default"
    );
    app.cmd(40021);
    assert_ne!(
        app.find(app.main, "RICHEDIT50W", 100),
        0,
        "Formatted view unavailable"
    );
    let markdown = app.snapshot("markdown", false, false);
    app.cmd(40021);
    app.assert_source(md);
    println!("Markdown source round trip: identical");
    app.cmd(40020);
    app.cmd(40007);
    app.size(1160, 870);
    let mut settings = app.snapshot("settings", true, false);
    app.check_spelling(&mut settings);
    app.cmd(40019);
    app.size(400, 784);
    let narrow = app.snapshot("narrow", true, false);
    app.cmd(40007);
    app.size(470, 800);
    app.cmd(40020);
    app.guarded(app.main);
    assert_ne!(unsafe { SetWindowPos(app.main, 0, 48, 12, 0, 0, 0x215) }, 0);
    let menu = app.snapshot("menu", false, true);
    let markdown = app.on_neutral(markdown, false);
    let dark = app.on_neutral(dark, true);
    let settings = app.on_neutral(settings, true);
    let narrow = app.on_neutral(narrow, false);
    let menu = app.on_neutral(menu, true);
    app.close();
    unsafe {
        let mut board = Screen::new(1280, 850);
        board.pixels().fill(0xffe8ebef);
        board.place(&markdown, 14, 14, 618);
        board.place(&dark, 648, 14, 618);
        board.place(&settings, 14, 345, 655);
        board.place(&narrow, 685, 345, 250);
        board.place(&menu, 951, 345, 288);
        board.save("native-contact");
    }
}
