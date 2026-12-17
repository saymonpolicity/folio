//! Optional end-to-end Windows test of the actual save/discard dialog.
//! rustc --edition 2021 tests/save_prompt_app.rs -o tests/save-prompt-app.exe
//! tests/save-prompt-app.exe target/release/folio.exe
//! All windows, requests, files and captured pixels belong to one test-owned
//! process, with no foreground input, user documents or desktop capture.
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{
    env, fs,
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant},
};
use storage_gui::*;
type H = isize;
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
impl Rect {
    fn w(self) -> i32 {
        self.r - self.l
    }
    fn h(self) -> i32 {
        self.b - self.t
    }
}
#[repr(C)]
#[derive(Default)]
struct Gui {
    size: u32,
    flags: u32,
    active: H,
    focus: H,
    capture: H,
    menu: H,
    move_size: H,
    caret: H,
    bounds: Rect,
}
fn focus_of(run: &TestChild, h: H) -> H {
    assert!(same_process(run, h));
    let mut info = Gui {
        size: std::mem::size_of::<Gui>() as u32,
        ..Gui::default()
    };
    let tid = unsafe { GetWindowThreadProcessId(h, std::ptr::null_mut()) };
    assert_ne!(unsafe { GetGUIThreadInfo(tid, &mut info) }, 0);
    info.focus
}
#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    w: i32,
    h: i32,
    planes: u16,
    depth: u16,
    compression: u32,
    bytes: u32,
    x: i32,
    y: i32,
    used: u32,
    important: u32,
}
#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(h: H, after: H, class: *const u16, title: *const u16) -> H;
    fn GetWindow(h: H, cmd: u32) -> H;
    fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    fn GetGUIThreadInfo(id: u32, info: *mut Gui) -> i32;
    fn GetWindowRect(h: H, p: *mut Rect) -> i32;
    fn GetClientRect(h: H, p: *mut Rect) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn IsWindowEnabled(h: H) -> i32;
    fn IsWindow(h: H) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn MonitorFromWindow(h: H, flags: u32) -> H;
    fn GetLayeredWindowAttributes(h: H, color: *mut u32, alpha: *mut u8, flags: *mut u32) -> i32;
    fn SetWindowPos(h: H, a: H, x: i32, y: i32, w: i32, b: i32, flags: u32) -> i32;
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn PrintWindow(h: H, dc: H, flags: u32) -> i32;
    fn SetProcessDpiAwarenessContext(h: H) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(h: H) -> H;
    fn DeleteDC(h: H) -> i32;
    fn CreateDIBSection(
        dc: H,
        info: *const BitmapInfoHeader,
        color: u32,
        p: *mut *mut u32,
        section: H,
        offset: u32,
    ) -> H;
    fn SelectObject(dc: H, h: H) -> H;
    fn DeleteObject(h: H) -> i32;
    fn GdiFlush() -> i32;
    fn GetObjectW(h: H, size: i32, out: *mut i32) -> i32;
}
fn font(run: &TestChild, h: H, dpi: u32, dip: i32, weight: i32, face: &str) {
    let handle = run.send(h, 0x31, 0, 0) as H; // WM_GETFONT, test-owned HWND.
    let mut lf = [0i32; 23]; // LOGFONTW: 28 bytes of fields followed by the UTF-16 name.
    assert_eq!(unsafe { GetObjectW(handle, 92, lf.as_mut_ptr()) }, 92);
    assert_eq!((lf[0], lf[4]), (-pxdip(dpi, dip), weight));
    let name = &wide(face);
    let data = unsafe { std::slice::from_raw_parts(lf.as_ptr().add(7).cast::<u16>(), 32) };
    assert_eq!(&data[..name.len()], name);
}
fn eventually<T>(mut check: impl FnMut() -> Option<T>, what: &str) -> T {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(r) = check() {
            return r;
        }
        assert!(Instant::now() < until, "{what}");
        sleep(Duration::from_millis(8));
    }
}
fn same_process(run: &TestChild, h: H) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let (mut a, mut b) = (0, 0);
        GetWindowThreadProcessId(h, &mut a) != 0
            && GetWindowThreadProcessId(run.main, &mut b) != 0
            && a == b
    }
}
fn owned(run: &TestChild, class: &str) -> Vec<H> {
    let mut h = 0;
    let class = wide(class);
    let mut out = vec![];
    loop {
        h = unsafe { FindWindowExW(0, h, class.as_ptr(), null()) };
        if h == 0 {
            return out;
        }
        if same_process(run, h) && unsafe { GetWindow(h, 4) } == run.main {
            out.push(h);
        }
    }
}
fn post(run: &TestChild, h: H, m: u32, w: usize) {
    assert!(same_process(run, h));
    assert_ne!(unsafe { PostMessageW(h, m, w, 0) }, 0);
}
fn prompt(run: &TestChild) -> H {
    eventually(
        || {
            owned(run, "#32770")
                .into_iter()
                .find(|&h| unsafe { IsWindowVisible(h) != 0 } && run.read(h) == "folio")
        },
        "No folio prompt",
    )
}
fn closed(h: H) {
    eventually(
        || (unsafe { IsWindow(h) } == 0).then_some(()),
        "Prompt stayed open",
    )
}
fn pxdip(dpi: u32, p: i32) -> i32 {
    (p * dpi as i32 + 48) / 96
}
fn rect(h: H, outer: bool) -> Rect {
    let mut r = Rect::default();
    assert_ne!(
        unsafe {
            if outer {
                GetWindowRect(h, &mut r)
            } else {
                GetClientRect(h, &mut r)
            }
        },
        0
    );
    r
}
fn client_pixels(run: &TestChild, h: H) -> (Rect, Vec<u32>) {
    assert!(same_process(run, h));
    assert!(unsafe { MonitorFromWindow(h, 0) } == 0);
    let r = rect(h, false);
    assert!(r.w() > 0 && r.h() > 0 && r.w() <= 4096 && r.h() <= 4096);
    let n = (r.w() * r.h()) as usize;
    unsafe {
        let dc = CreateCompatibleDC(0);
        assert_ne!(dc, 0);
        let b = BitmapInfoHeader {
            size: 40,
            w: r.w(),
            h: -r.h(),
            planes: 1,
            depth: 32,
            compression: 0,
            bytes: 0,
            x: 0,
            y: 0,
            used: 0,
            important: 0,
        };
        let mut p = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &b, 0, &mut p, 0, 0);
        assert!(!p.is_null());
        assert_ne!(dib, 0);
        let old = SelectObject(dc, dib);
        std::slice::from_raw_parts_mut(p, n).fill(0x7f00cafe);
        assert_ne!(PrintWindow(h, dc, 1), 0);
        GdiFlush();
        let pixels = std::slice::from_raw_parts(p, n).to_vec();
        SelectObject(dc, old);
        DeleteObject(dib);
        DeleteDC(dc);
        (r, pixels)
    }
}
fn bmp(path: &Path, r: Rect, px: &[u32]) {
    let mut f = fs::File::create(path).unwrap();
    f.write_all(b"BM").unwrap();
    for x in [
        54 + px.len() as u32 * 4,
        0,
        54,
        40,
        r.r as u32,
        (-r.b) as u32,
        0x00200001,
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        f.write_all(&x.to_le_bytes()).unwrap();
    }
    for x in px {
        f.write_all(&(0xff000000 | x).to_le_bytes()).unwrap();
    }
}
fn check_card(run: &TestChild, h: H, dark: bool, name: &str, out: Option<&Path>, three: bool) {
    let dpi = unsafe { GetDpiForWindow(run.main) };
    assert_eq!(unsafe { IsWindowEnabled(run.main) }, 0);
    assert_eq!(owned(run, "#32770").len(), 1, "Dialog must be unique");
    let title = run.child(h, "STATIC", 3001);
    let body = run.child(h, "STATIC", 3002);
    font(run, title, dpi, 20, 600, "Segoe UI Variable Text Semibold");
    font(run, body, dpi, 14, 400, "Segoe UI Variable Text");
    assert_eq!(run.read(title), "folio");
    assert!(
        run.read(body).contains(name),
        "Filename missing from accessible text"
    );
    let mut rows = vec![];
    for id in if three { vec![1, 7, 2] } else { vec![1, 2] } {
        let btn = run.child(h, "BUTTON", id);
        font(run, btn, dpi, 14, 400, "Segoe UI Variable Text");
        let label = run.read(btn);
        assert!(!label.is_empty());
        if three {
            assert!(match id {
                1 => ["Сохранить", "Save"].contains(&label.as_str()),
                7 => ["Не сохранять", "Don't save"].contains(&label.as_str()),
                _ => ["Отмена", "Cancel"].contains(&label.as_str()),
            });
        }
        let r = rect(btn, true);
        assert!(r.h() >= pxdip(dpi, 32));
        rows.push(r);
    }
    assert!(rows.windows(2).all(|p| p[0].r < p[1].l && p[0].t == p[1].t));
    let (r, pixels) = client_pixels(run, h);
    let top = pixels[(r.w() * 8 + 20) as usize] & 0xffffff;
    let foot = pixels[((r.h() - 12) * r.w() + 20) as usize] & 0xffffff;
    let colors = if dark {
        (0x2b2b2b, 0x202020)
    } else {
        (0xffffff, 0xf3f3f3)
    };
    assert_eq!((top, foot), colors, "Client screenshot had wrong theme");
    assert!(
        pixels.iter().all(|&v| v != 0x7f00cafe),
        "Some pixels were not painted"
    );
    let b = rect(body, true);
    println!(
        "{} dialog {}×{}, body {}×{}, DPI {dpi}, planes #{top:06x} / #{foot:06x}",
        if dark { "Dark" } else { "Light" },
        r.w(),
        r.h(),
        b.w(),
        b.h()
    );
    let default = run.send(h, 0x400, 0, 0);
    assert_eq!(
        default & 0xffff,
        if three { 1 } else { 2 },
        "Default choice"
    );
    if let Some(out) = out {
        bmp(out, r, &pixels);
    }
}

fn tab(exe: &Path, dark: bool, out: Option<&Path>) {
    let dir = Profile::create();
    let (a, b) = dir.paths();
    fs::write(
        dir.0.join("settings.ini"),
        if dark { "theme=2" } else { "theme=1" },
    )
    .unwrap();
    let run = TestChild::launch(exe, &dir.0, &[&a, &b]);
    run.replace("Original\r\n", "Изменённое 🍏\r\nДве строки");
    // Exercise the dimming branch without putting the test on any display.
    let moved = unsafe { SetWindowPos(run.main, 0, -30000, -30000, 0, 0, 0x255) };
    assert_ne!(moved, 0);
    assert_eq!(unsafe { MonitorFromWindow(run.main, 0) }, 0);
    post(&run, run.main, 0x111, 40010);
    let h = prompt(&run);
    let mut overlays = owned(&run, "folio.ModalDim.v1");
    assert_eq!(overlays.len(), 1);
    let layer = overlays.remove(0);
    let mut a8 = 0;
    let mut f = 0;
    assert_ne!(
        unsafe { GetLayeredWindowAttributes(layer, std::ptr::null_mut(), &mut a8, &mut f) },
        0
    );
    assert_eq!((a8, f), (77, 2));
    check_card(&run, h, dark, "🍏 second.txt", out, true);
    // Another close while modal neither changes state nor makes a second dialog.
    post(&run, run.main, 0x10, 0);
    let initial = run.send(h, 0x400, 0, 0);
    assert_eq!(initial & 0xffff, 1);
    assert_eq!(owned(&run, "#32770"), vec![h]);
    let save = run.child(h, "BUTTON", 1);
    let discard = run.child(h, "BUTTON", 7);
    let cancel = run.child(h, "BUTTON", 2);
    eventually(
        || (focus_of(&run, h) == save).then_some(()),
        "Initial focus not on Save",
    );
    post(&run, save, 0x100, 9); // Tab through the native dialog's message loop.
    eventually(
        || (focus_of(&run, h) == discard).then_some(()),
        "Tab did not reach Discard",
    );
    post(&run, discard, 0x100, 9);
    eventually(
        || (focus_of(&run, h) == cancel).then_some(()),
        "Tab did not reach Cancel",
    );
    // Native previous-tab equivalent; no global key-state injection for Shift.
    run.send(h, 0x28, 1, 0);
    eventually(
        || (focus_of(&run, h) == discard).then_some(()),
        "Previous button",
    );
    // A synthetically queued Escape exercises the actual dialog message loop.
    post(&run, h, 0x100, 27);
    closed(h);
    closed(layer);
    assert_ne!(unsafe { IsWindowEnabled(run.main) }, 0);
    run.expect("Изменённое 🍏\r\nДве строки");
    assert_eq!(fs::read_to_string(&b).unwrap(), "Original\n");
    post(&run, run.main, 0x111, 40010);
    let h = prompt(&run);
    let confirm = run.child(h, "BUTTON", if dark { 1 } else { 7 });
    if dark {
        post(&run, confirm, 0x100, 13); // default Enter
    } else {
        post(&run, confirm, 0xf5, 0); // native BUTTON BM_CLICK, no mouse
    }
    closed(h);
    run.expect("First\r\nfile");
    assert_eq!(
        fs::read_to_string(&b).unwrap(),
        if dark {
            "Изменённое 🍏\nДве строки"
        } else {
            "Original\n"
        }
    );
    run.close();
    assert_eq!(dir.restore().tabs.len(), 1);
    println!(
        "PASS close-tab: default, unique modal, Escape, Save/Discard, untouched other document"
    );
}

fn window_close(exe: &Path) {
    let dir = Profile::create();
    let (a, b) = dir.paths();
    fs::write(dir.0.join("settings.ini"), "theme=2\nrestore=0\n").unwrap();
    let run = TestChild::launch(exe, &dir.0, &[&a, &b]);
    run.replace("Original\r\n", "Two changed");
    run.command(PREVIOUS);
    run.replace("First\r\nfile", "One changed");
    post(&run, run.main, 0x10, 0);
    let h = prompt(&run);
    assert!(run
        .read(run.child(h, "STATIC", 3002))
        .contains("первый файл.txt"));
    let no = run.child(h, "BUTTON", 7);
    post(&run, no, 0xf5, 0);
    closed(h);
    let second = prompt(&run);
    assert!(run
        .read(run.child(second, "STATIC", 3002))
        .contains("🍏 second.txt"));
    post(&run, second, 0x10, 0);
    closed(second);
    run.expect("One changed");
    run.command(NEXT);
    run.expect("Two changed");
    assert_eq!(fs::read_to_string(&a).unwrap(), "First\nfile");
    assert_eq!(fs::read_to_string(&b).unwrap(), "Original\n");
    // Returning to the already declined tab still shows its unsaved text:
    // discard isn't applied until the entire multi-tab close has succeeded.
    post(&run, run.main, 0x10, 0);
    for name in ["первый файл.txt", "🍏 second.txt"] {
        let h = prompt(&run);
        assert!(run.read(run.child(h, "STATIC", 3002)).contains(name));
        post(&run, run.child(h, "BUTTON", 7), 0xf5, 0);
        closed(h);
    }
    closed(run.main);
    println!("PASS close-window: two dirty tabs, cancel keeps both drafts and restores owner");
}

fn conflicts(exe: &Path) {
    let dir = Profile::create();
    let (_a, b) = dir.paths();
    fs::write(dir.0.join("settings.ini"), "theme=2").unwrap();
    let run = TestChild::launch(exe, &dir.0, &[&b]);
    run.replace("Original\r\n", "My unsaved changes");
    fs::write(&b, "Different external data").unwrap();
    post(&run, run.main, 0x111, 40010);
    let h = prompt(&run);
    post(&run, run.child(h, "BUTTON", 1), 0xf5, 0);
    closed(h);
    let warning = prompt(&run);
    check_card(&run, warning, true, "🍏 second.txt", None, false);
    post(&run, warning, 0x100, 27);
    closed(warning);
    run.expect("My unsaved changes");
    assert_eq!(fs::read_to_string(&b).unwrap(), "Different external data");
    run.close();

    let run = TestChild::launch(exe, &dir.0, &[&b]);
    run.expect("My unsaved changes");
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&b)
        .unwrap();
    post(&run, run.main, 0x111, 40004);
    let h = prompt(&run);
    post(&run, run.child(h, "BUTTON", 1), 0xf5, 0);
    closed(h);
    let error = prompt(&run);
    assert_eq!(run.read(run.child(error, "BUTTON", 2)), "OK");
    post(&run, run.child(error, "BUTTON", 2), 0xf5, 0);
    closed(error);
    run.expect("My unsaved changes");
    assert_eq!(fs::read_to_string(&b).unwrap(), "Different external data");
    drop(locked);
    run.close();
    assert!(dir
        .restore()
        .tabs
        .iter()
        .any(|t| t.dirty && t.text == "My unsaved changes"));
    println!("PASS conflict/locked-file error: replace defaults to cancel, neither branch discarded draft");
}
fn reference_name(exe: &Path, out: &Path) {
    // Same short, synthetic filename as the visual reference, not the real file.
    let dir = Profile::create();
    let path = dir.0.join("выв.txt");
    fs::write(&path, "before").unwrap();
    fs::write(dir.0.join("settings.ini"), "theme=2").unwrap();
    let run = TestChild::launch(exe, &dir.0, &[&path]);
    run.replace("before", "выв");
    post(&run, run.main, 0x111, 40010);
    let h = prompt(&run);
    check_card(&run, h, true, "выв.txt", Some(out), true);
    let r = rect(h, true);
    let dpi = unsafe { GetDpiForWindow(run.main) };
    if dpi == 120 {
        assert!(
            (r.w() - 456).abs() <= 5 && (r.h() - 236).abs() <= 5,
            "Reference size: {r:?}"
        );
    }
    post(&run, h, 0x100, 27);
    closed(h);
    run.close();
    fs::remove_file(path).unwrap();
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let mut args = env::args_os().skip(1);
    let exe = PathBuf::from(args.next().expect("path to folio.exe"))
        .canonicalize()
        .unwrap();
    assert_eq!(exe.file_name().unwrap(), "folio.exe");
    let preview = args.next().map(PathBuf::from);
    let dark = preview.as_ref().map(|p| p.join("save-confirm-dark.bmp"));
    let light = preview.as_ref().map(|p| p.join("save-confirm-light.bmp"));
    tab(&exe, true, dark.as_deref());
    tab(&exe, false, light.as_deref());
    if let Some(dir) = preview.as_ref() {
        reference_name(&exe, &dir.join("save-reference-dark.bmp"));
    }
    window_close(&exe);
    conflicts(&exe);
}
