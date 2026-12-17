//! Windows x64: actual folio.exe settings integration, in a synthetic profile.
//! rustc --edition 2021 tests/settings_choices_app.rs -o tests/settings-choices-app.exe
//! tests/settings-choices-app.exe target/release/folio.exe
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{
    env, fs,
    path::{Path, PathBuf},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant},
};
use storage_gui::*;
type H = isize;

#[repr(C)]
#[derive(Default, Copy, Clone, Debug)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
#[repr(C)]
struct Bitmap {
    size: u32,
    w: i32,
    h: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    bytes: u32,
    x: i32,
    y: i32,
    used: u32,
    important: u32,
}
#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(context: H) -> i32;
    fn FindWindowExW(h: H, after: H, class: *const u16, title: *const u16) -> H;
    fn GetWindow(h: H, cmd: u32) -> H;
    fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn IsWindow(h: H) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, cy: i32, flags: u32) -> i32;
    fn MonitorFromWindow(h: H, flags: u32) -> H;
    fn PrintWindow(h: H, dc: H, flags: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateDIBSection(
        dc: H,
        bi: *const Bitmap,
        usage: u32,
        bits: *mut *mut u32,
        section: H,
        off: u32,
    ) -> H;
    fn SelectObject(h: H, p: H) -> H;
    fn DeleteObject(h: H) -> i32;
    fn DeleteDC(dc: H) -> i32;
    fn GdiFlush() -> i32;
}
const POPUP: &str = "folio.Popup.v1";
const DIALOG: &str = "#32770";
const KEY: u32 = 0x100;
const TAB: usize = 9;
const ENTER: usize = 13;
const DOWN: usize = 40;
const UP: usize = 38;
const ESC: usize = 27;

fn eventually<T>(mut f: impl FnMut() -> Option<T>, what: &str) -> T {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if let Some(x) = f() {
            return x;
        }
        assert!(Instant::now() < deadline, "{what}");
        sleep(Duration::from_millis(8));
    }
}
fn own(run: &TestChild, h: H) -> bool {
    if h == 0 {
        return false;
    }
    let (mut app, mut pid) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(run.main, &mut app) != 0
            && GetWindowThreadProcessId(h, &mut pid) != 0
            && pid == app
    }
}
fn windows(run: &TestChild, kind: &str) -> Vec<H> {
    let mut out = vec![];
    let mut h = 0;
    let cls = wide(kind);
    loop {
        h = unsafe { FindWindowExW(0, h, cls.as_ptr(), null()) };
        if h == 0 {
            return out;
        }
        if own(run, h) && unsafe { GetWindow(h, 4) } == run.main {
            out.push(h);
        }
    }
}
fn popup(run: &TestChild) -> H {
    eventually(
        || {
            let h = *windows(run, POPUP).first()?;
            // Windows publishes the HWND before the application's creation path
            // returns. Wait a compositor interval, then confirm it still exists.
            sleep(Duration::from_millis(25));
            (unsafe { IsWindow(h) } != 0).then_some(h)
        },
        "dropdown did not open",
    )
}
fn alert(run: &TestChild) -> H {
    eventually(
        || {
            windows(run, DIALOG)
                .into_iter()
                .find(|&h| run.read(h) == "folio")
        },
        "confirmation did not open",
    )
}
fn post(run: &TestChild, h: H, m: u32, k: usize) {
    assert!(own(run, h));
    assert_ne!(unsafe { PostMessageW(h, m, k, 0) }, 0);
}
fn key(run: &TestChild, k: usize) {
    post(run, run.main, KEY, k);
    // Deliver keystrokes at human cadence rather than a single unpaced queue
    // burst while the Settings transition is still updating its layout.
    sleep(Duration::from_millis(28));
}
fn closed(h: H) {
    eventually(
        || (unsafe { IsWindow(h) } == 0).then_some(()),
        "control did not close",
    );
    // Let the queued command consume the selection before the next action.
    sleep(Duration::from_millis(30));
}
fn press(run: &TestChild, h: H, x: i32, y: i32) {
    let packed = x as isize | ((y as isize) << 16);
    run.send(h, 0x201, 1, packed);
    run.send(h, 0x202, 0, packed);
}
fn px(i: i32, dpi: u32) -> i32 {
    (i * dpi as i32 + 48) / 96
}
fn click_card(run: &TestChild, center: i32) {
    let dpi = unsafe { GetDpiForWindow(run.main) };
    press(run, run.main, px(390, dpi), px(center, dpi));
}
fn click_row(run: &TestChild, h: H, i: i32) {
    let dpi = unsafe { GetDpiForWindow(run.main) };
    press(
        run,
        h,
        px(78, dpi),
        px(4, dpi) + i * px(34, dpi) + px(34, dpi) / 2,
    );
    closed(h);
}
fn rgba(run: &TestChild, h: H) -> (Rect, Vec<u32>) {
    assert!(own(run, h));
    assert_eq!(unsafe { IsWindowVisible(run.main) }, 0);
    // Native PrintWindow needs a shown HWND. Place only this fixture off all
    // monitors without activation and let its normal action dismiss it.
    assert_ne!(
        unsafe { SetWindowPos(h, 0, -30000, -30000, 0, 0, 0x255) },
        0
    );
    assert_eq!(unsafe { MonitorFromWindow(h, 0) }, 0);
    let mut r = Rect::default();
    assert_ne!(unsafe { GetClientRect(h, &mut r) }, 0);
    assert!(r.r >= 80 && r.b >= 40 && r.r < 2000 && r.b < 1000);
    let n = (r.r * r.b) as usize;
    let b = Bitmap {
        size: 40,
        w: r.r,
        h: -r.b,
        planes: 1,
        bits: 32,
        compression: 0,
        bytes: 0,
        x: 0,
        y: 0,
        used: 0,
        important: 0,
    };
    unsafe {
        let dc = CreateCompatibleDC(0);
        assert_ne!(dc, 0);
        let mut ptr = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &b, 0, &mut ptr, 0, 0);
        assert!(!ptr.is_null());
        assert_ne!(bitmap, 0);
        let old = SelectObject(dc, bitmap);
        std::slice::from_raw_parts_mut(ptr, n).fill(0x7f00cafe);
        assert_ne!(PrintWindow(h, dc, 1), 0);
        GdiFlush();
        let result = std::slice::from_raw_parts(ptr, n).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        (r, result)
    }
}
fn check(run: &TestChild, h: H, dark: bool, rows: usize, highlight: Option<usize>) {
    let d = |v| px(v, unsafe { GetDpiForWindow(run.main) });
    let (r, pixels) = rgba(run, h);
    let paper = if dark { 0x2c2c2c } else { 0xf9f9f9 };
    let hover = if dark { 0x3b3b3b } else { 0xececec };
    assert_eq!(r.b, d(8) + rows as i32 * d(34));
    assert_eq!(pixels[30] & 0xffffff, paper);
    for j in 0..rows {
        let p = pixels[((d(4) + j as i32 * d(34) + d(34) / 2) * r.r + d(6)) as usize] & 0xffffff;
        assert_eq!(
            p,
            if highlight == Some(j) { hover } else { paper },
            "focused option {j} in {rows}-row dropdown"
        );
    }
    println!(
        "{} {} options at {} DPI, pixel height {}, keyboard highlight {:?}",
        if dark { "Dark" } else { "Light" },
        rows,
        unsafe { GetDpiForWindow(run.main) },
        r.b,
        highlight
    );
}
fn open_settings(run: &TestChild) {
    run.command(40007);
    eventually(
        || {
            let title = run.read(run.main);
            (title.contains("Параметры") || title.contains("Settings")).then_some(())
        },
        "Settings page did not become active",
    );
    // The 320 ms slide changes the mouse hit rectangles until it completes.
    sleep(Duration::from_millis(345));
}
fn setting(dir: &Profile, key: &str) -> String {
    let s = fs::read_to_string(dir.0.join("settings.ini")).unwrap();
    s.lines()
        .find_map(|x| {
            let (l, r) = x.split_once('=')?;
            (l == key).then(|| r.to_owned())
        })
        .expect("missing setting")
}

fn round_trip(exe: &Path, dark: bool) {
    let dir = Profile::create();
    fs::write(
        dir.0.join("settings.ini"),
        format!(
            "theme={}\ntabs=1\nrestore=1\nwindow=36,36,1280,980\n",
            if dark { 2 } else { 1 }
        ),
    )
    .unwrap();
    let run = TestChild::launch(exe, &dir.0, &[]);
    assert_eq!(
        unsafe { GetDpiForWindow(run.main) },
        120,
        "Acceptance fixture requires Windows at 125%"
    );
    open_settings(&run);
    // Same mouse route as the real controls. Fixture settings card centers:
    // Theme 208 DIP, Opening files 568 DIP, startup 644 DIP (wide layout).
    for (point, rows) in [(208, 3), (568, 2), (644, 2)] {
        click_card(&run, point);
        let h = popup(&run);
        check(&run, h, dark, rows, None);
        key(&run, ESC);
        closed(h);
    }
    assert_eq!(setting(&dir, "tabs"), "1");
    assert_eq!(setting(&dir, "restore"), "1");

    // Navigate from the top with the real message loop, not the app's settings API.
    for _ in 0..6 {
        key(&run, TAB);
    }
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(0));
    key(&run, DOWN);
    key(&run, ESC);
    closed(h);
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(0)); // Escape did not apply the highlighted alternative.
    key(&run, ENTER); // Selecting the same value must not toggle the preference.
    closed(h);
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(0));
    key(&run, DOWN);
    key(&run, ENTER);
    closed(h);
    println!("selected new-window mode; visiting Startup with Tab");
    key(&run, TAB); // next settings card, Startup
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(0));
    key(&run, DOWN);
    key(&run, ENTER);
    closed(h);
    let confirm = alert(&run);
    assert_eq!(run.send(confirm, 0x400, 0, 0) & 0xffff, 2);
    post(&run, confirm, KEY, ESC);
    closed(confirm);
    assert_eq!(setting(&dir, "restore"), "1");
    println!("startup confirmation cancelled; visiting again with mouse");
    // Use a mouse choice for the actual state change in the other group.
    click_card(&run, 644);
    let h = popup(&run);
    click_row(&run, h, 1);
    let confirm = alert(&run);
    let go = run.child(confirm, "BUTTON", 1);
    assert!(["Отключить", "Turn off"].contains(&run.read(go).as_str()));
    post(&run, go, 0x00f5, 0);
    closed(confirm);
    run.close();
    assert_eq!(setting(&dir, "tabs"), "0");
    assert_eq!(setting(&dir, "restore"), "0");

    println!("reload with previous choices");
    let run = TestChild::launch(exe, &dir.0, &[]);
    run.expect("");
    open_settings(&run);
    for _ in 0..6 {
        key(&run, TAB);
    }
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(1));
    key(&run, UP);
    key(&run, ENTER);
    closed(h);
    key(&run, TAB);
    key(&run, ENTER);
    let h = popup(&run);
    check(&run, h, dark, 2, Some(1));
    key(&run, UP);
    key(&run, ENTER);
    closed(h);
    assert!(windows(&run, DIALOG).is_empty());
    key(&run, ESC);
    run.replace("", "Синтетический черновик 🍏");
    run.close();
    assert_eq!(setting(&dir, "tabs"), "1");
    assert_eq!(setting(&dir, "restore"), "1");

    let run = TestChild::launch(exe, &dir.0, &[]);
    run.expect("Синтетический черновик 🍏");
    run.close();
    println!("PASS actual mouse/Tab/arrows/Enter/Escape, no-op selection, confirmation/cancel, prefs restart and recovered draft");
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let exe = PathBuf::from(env::args_os().nth(1).expect("path to the actual folio.exe"))
        .canonicalize()
        .unwrap();
    assert_eq!(exe.file_name().unwrap(), "folio.exe");
    for dark in [true, false] {
        round_trip(&exe, dark);
    }
}
