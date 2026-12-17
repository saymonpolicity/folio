//! Dedicated, synthetic release probe. The launched child is the only window
//! that can be queried or closed. The profile has no relation to user data.
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    ptr::null,
    thread::sleep,
    time::{Duration, Instant},
};
type H = isize;
#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: H, after: H, c: *const u16, t: *const u16) -> H;
    fn GetWindowThreadProcessId(h: H, p: *mut u32) -> u32;
    fn GetDpiForWindow(h: H) -> u32;
    fn GetWindowRect(h: H, r: *mut i32) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn IsZoomed(h: H) -> i32;
    fn SetProcessDpiAwarenessContext(c: H) -> H;
}
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(path: *const u16, reserved: H, flags: u32) -> H;
    fn GetProcAddress(module: H, name: *const u8) -> *const std::ffi::c_void;
}
unsafe fn dwm_get() -> unsafe extern "system" fn(H, u32, *mut i32, u32) -> i32 {
    let lib = LoadLibraryExW(
        "dwmapi.dll\0".encode_utf16().collect::<Vec<_>>().as_ptr(),
        0,
        0x800,
    );
    let fun = GetProcAddress(lib, b"DwmGetWindowAttribute\0".as_ptr());
    assert!(!fun.is_null());
    std::mem::transmute(fun)
}
fn own(h: H, pid: u32) -> bool {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut id);
    }
    id == pid
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let mut args = env::args().skip(1);
    let input = PathBuf::from(args.next().unwrap()).canonicalize().unwrap();
    assert_eq!(input.file_name().unwrap(), "folio.exe");
    let label = args.next().unwrap();
    assert!(label.chars().all(|c| c.is_ascii_alphabetic()) && label.starts_with("Frame"));
    let dir = env::current_dir().unwrap().join("qa").join(&label);
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(format!("{label}.exe"));
    fs::copy(input, &exe).unwrap();
    let doc = dir.join(format!("{label}.txt"));
    fs::write(&doc, "folio | Windows 11 | Caption QA").unwrap();
    let theme = if args.next().as_deref() == Some("light") {
        1
    } else {
        2
    };
    let max = if args.next().as_deref() == Some("max") {
        1
    } else {
        0
    };
    fs::write(
        dir.join("settings.ini"),
        format!("theme={theme}\nwindow=30,50,715,340\nmaximized={max}\nrestore=0\n"),
    )
    .unwrap();
    let mut proc = Command::new(exe)
        .arg(doc)
        .env("FOLIO_PROFILE", &dir)
        .current_dir(&dir)
        .show_window(if max == 1 { 3 } else { 4 })
        .spawn()
        .unwrap();
    let start = Instant::now();
    let id = proc.id();
    let class = "folio.Window.v1\0".encode_utf16().collect::<Vec<_>>();
    let h = loop {
        let mut a = 0;
        loop {
            a = unsafe { FindWindowExW(0, a, class.as_ptr(), null()) };
            if a == 0 || own(a, id) {
                break;
            }
        }
        if a != 0 && unsafe { IsWindowVisible(a) } != 0 {
            break a;
        }
        if start.elapsed().as_secs() > 8 || proc.try_wait().unwrap().is_some() {
            return;
        }
        sleep(Duration::from_millis(20));
    };
    sleep(Duration::from_millis(340));
    if !own(h, id) {
        return;
    }
    unsafe {
        let mut w = [0i32; 4];
        let mut r = [0i32; 4];
        let mut nc = 0i32;
        let mut mica = -1;
        GetWindowRect(h, w.as_mut_ptr());
        let d = GetDpiForWindow(h) as i32;
        let get = dwm_get();
        let hr = get(h, 5, r.as_mut_ptr(), 16);
        get(h, 1, &mut nc, 4);
        get(h, 38, &mut mica, 4);
        println!("pid={id} label={label} window={w:?} dpi={d} NC={nc} Mica={mica} max={} dwm_rect_hresult={hr:x} buttons={r:?}",IsZoomed(h));
        let tests = [23, 69, 115].map(|delta| {
            let x = w[2] - delta * d / 96;
            let y = w[1] + 18 * d / 96;
            SendMessageW(
                h,
                0x84,
                0,
                (x as u16 as isize) | ((y as u16 as isize) << 16),
            )
        });
        println!("NC hit close/max/min: {tests:?}");
    }
    while start.elapsed().as_secs() < 75 && !dir.join("finish").exists() {
        if proc.try_wait().unwrap().is_some() {
            return;
        }
        sleep(Duration::from_millis(250));
    }
    if own(h, id) {
        unsafe {
            PostMessageW(h, 16, 0, 0);
        }
    }
}
