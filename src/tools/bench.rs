//! Real EXE probe. Isolated profiles, SW_SHOWNOACTIVATE, no system-wide input.
use std::{
    env, fs,
    mem::size_of,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
type H = isize;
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
    fn LoadLibraryExW(s: *const u16, h: H, f: u32) -> H;
    fn GetProcAddress(h: H, s: *const u8) -> H;
}
#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: H, after: H, c: *const u16, t: *const u16) -> H;
    fn GetWindowThreadProcessId(h: H, p: *mut u32) -> u32;
    fn GetDlgCtrlID(h: H) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn GetSystemMetrics(metric: i32) -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32;
    fn SendMessageTimeoutW(
        h: H,
        m: u32,
        w: usize,
        l: isize,
        f: u32,
        ms: u32,
        out: *mut usize,
    ) -> isize;
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn GetGuiResources(h: H, flags: u32) -> u32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn own(h: H, id: u32) -> bool {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut p);
    }
    p == id
}
fn find(pid: u32, parent: H, class: &[u16], cid: i32) -> H {
    let mut h = 0;
    loop {
        h = unsafe { FindWindowExW(parent, h, class.as_ptr(), null()) };
        if h == 0 {
            return 0;
        }
        if own(h, pid)
            && unsafe { IsWindowVisible(h) } != 0
            && (cid == 0 || unsafe { GetDlgCtrlID(h) } == cid)
        {
            return h;
        }
    }
}
fn send(h: H, m: u32, w: usize, l: isize) -> usize {
    let mut n = 0;
    assert_ne!(
        unsafe { SendMessageTimeoutW(h, m, w, l, 3, 3000, &mut n) },
        0,
        "No reply to message {m:x}"
    );
    n
}
fn memory(p: &Child) -> Counters {
    let mut c = Counters {
        cb: size_of::<Counters>() as u32,
        ..Default::default()
    };
    let h = p.as_raw_handle() as H;
    assert_ne!(unsafe { K32GetProcessMemoryInfo(h, &mut c, c.cb) }, 0);
    assert!(
        c.private_ws > 0 && c.private_ws <= c.ws,
        "Private working set unavailable {c:?}"
    );
    c
}
fn dwm(h: H) -> i32 {
    unsafe {
        let lib = LoadLibraryExW(wide("dwmapi.dll").as_ptr(), 0, 0x800);
        let fp = GetProcAddress(lib, b"DwmGetWindowAttribute\0".as_ptr());
        if fp == 0 {
            return -1;
        }
        let f: unsafe extern "system" fn(H, u32, *mut i32, u32) -> i32 = std::mem::transmute(fp);
        let mut v = -1;
        let hr = f(h, 38, &mut v, 4);
        if hr != 0 {
            -1
        } else {
            v
        }
    }
}
// If a regression causes an assertion to fail, close only this isolated
// application's window. Never leave the synthetic test session on the desktop.
struct Cleanup(H, u32);
impl Drop for Cleanup {
    fn drop(&mut self) {
        if own(self.0, self.1) {
            unsafe {
                PostMessageW(self.0, 16, 0, 0);
            }
        }
    }
}
fn one(exe: &Path, profile: &Path, kind: &str, index: usize, idle: u64) {
    fs::create_dir_all(profile).unwrap();
    let cls = wide("folio.Window.v1");
    let txt = wide(if kind == "markdown" {
        "RICHEDIT50W"
    } else {
        "EDIT"
    });
    let mut command = Command::new(exe);
    command
        .current_dir(profile)
        .env("FOLIO_PROFILE", profile)
        .show_window(4);
    if kind == "markdown" {
        let path = profile.join("format.md");
        fs::write(
            &path,
            "# Черновик\r\n\r\nПривет, **мир**. *Пример* и ~~удалено~~ [ссылка](local)\r\n🌿 Test",
        )
        .unwrap();
        command.arg(path);
    }
    let start = Instant::now();
    let mut p = command.spawn().unwrap();
    let id = p.id();
    let mut requested_markdown = false;
    let mut observed = 0.0;
    let (main, edit) = loop {
        assert!(
            start.elapsed().as_secs_f64() < 10.,
            "No window in 10 seconds, exit {:?}",
            p.try_wait()
        );
        let main = find(id, 0, &cls, 0);
        if main != 0 {
            if observed == 0. {
                observed = start.elapsed().as_secs_f64() * 1000.
            }
            if kind == "markdown" && !requested_markdown && find(id, main, &wide("EDIT"), 100) != 0
            {
                send(main, 0x111, 40021, 0);
                requested_markdown = true;
            }
            let e = find(id, main, &txt, 100);
            if e != 0 {
                break (main, e);
            }
        }
        std::thread::yield_now()
    };
    let _cleanup = Cleanup(main, id);
    let n = send(edit, 14, 0, 0);
    let ready = start.elapsed().as_secs_f64() * 1000.;
    let typing = if kind == "typed" || kind == "first" || kind == "restored" || kind == "markdown" {
        assert!(kind == "restored" || kind == "markdown" || n == 0);
        send(edit, 0x102, 0x44f, 1);
        let t = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(send(edit, 14, 0, 0), n + 1);
        if kind == "markdown" {
            send(edit, 0xc7, 0, 0);
        } else {
            send(edit, 0x102, 8, 1);
        }
        assert_eq!(send(edit, 14, 0, 0), n);
        t
    } else {
        0.0
    };
    let h = p.as_raw_handle() as H;
    // Timing ends before moving our own, non-activated test window off-screen.
    // No working-set manipulation and no global keyboard/mouse injection.
    assert!(own(main, id));
    unsafe {
        SetWindowPos(
            main,
            1,
            GetSystemMetrics(76) - 6000,
            GetSystemMetrics(77) - 6000,
            0,
            0,
            0x11,
        );
    }
    let backdrop = dwm(main);
    let pending = memory(&p);
    sleep(Duration::from_millis(idle));
    let stable = memory(&p);
    let gdi = unsafe { GetGuiResources(h, 0) };
    let user = unsafe { GetGuiResources(h, 1) };
    println!("{kind},{index},{observed:.3},{ready:.3},{typing:.3},{backdrop},{n},{},{},{},{},{},{},{},{}",pending.private_ws,stable.private_ws,stable.private,stable.ws,stable.peak_ws,gdi,user,idle);
    if kind == "seed" {
        for j in 0..=3 {
            if j != 0 {
                send(main, 273, 40001, 0);
            }
            let e = find(id, main, &txt, 100);
            assert_ne!(e, 0);
            let s = wide(&format!(
                "Draft {} | Проверка сохранения №{}\r\nДобро пожаловать 🌤\r\n{}",
                j + 1,
                j + 1,
                "Windows · Rust · Блокнот.\r\n".repeat(24)
            ));
            send(e, 0xc2, 1, s.as_ptr() as _);
        }
    }
    assert!(own(main, id));
    unsafe {
        PostMessageW(main, 16, 0, 0);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while p.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(15))
    }
    assert!(p.wait().unwrap().success());
}
fn main() {
    let mut args = env::args_os().skip(1);
    let exe = PathBuf::from(args.next().expect("folio.exe path"))
        .canonicalize()
        .unwrap();
    assert_eq!(exe.file_name().unwrap(), "folio.exe");
    let runs = args
        .next()
        .and_then(|s| s.to_str()?.parse().ok())
        .unwrap_or(7usize)
        .clamp(1, 40);
    let idle = args
        .next()
        .and_then(|s| s.to_str()?.parse().ok())
        .unwrap_or(2500u64)
        .clamp(500, 30000);
    let base = env::temp_dir().join(format!(
        "folio-bench-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&base).unwrap();
    println!("case,run,visible_ms,responsive_ms,first_character_ms,backdrop,initial_characters,initial_private_ws,private_ws,private_bytes,working_set,peak_ws,gdi_handles,user_handles,idle_ms");
    one(&exe, &base.join("first"), "first", 1, idle);
    for i in 1..=runs {
        one(&exe, &base.join(format!("empty-{i}")), "empty", i, idle);
    }
    for i in 1..=runs {
        one(&exe, &base.join(format!("typed-{i}")), "typed", i, idle);
    }
    one(&exe, &base.join("restored"), "seed", 1, 500);
    for i in 1..=runs {
        one(&exe, &base.join("restored"), "restored", i, idle);
    }
    for i in 1..=runs.min(3) {
        one(&exe, &base.join(format!("md-{i}")), "markdown", i, idle);
    }
}
