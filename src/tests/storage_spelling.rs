//! Optional synthetic spell-check test. Pass a folio.exe compiled here.
//! SW_HIDE figures are supplementary, not a substitute for a visible-window benchmark.
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{
    env,
    ffi::c_void,
    fs,
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};
use storage_gui::*;

#[repr(C)]
#[derive(Default)]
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
    fn K32GetProcessMemoryInfo(h: *mut c_void, c: *mut Counters, cb: u32) -> i32;
}

fn measure(app: &TestChild, label: &str) {
    let mut c = Counters {
        cb: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
    assert_ne!(
        unsafe { K32GetProcessMemoryInfo(app.handle(), &mut c, c.cb) },
        0
    );
    assert!(c.private_ws > 0 && c.private_ws <= c.ws);
    println!(
        "{label}: private WS={} private bytes={} WS={}",
        c.private_ws, c.private, c.ws
    );
}

fn correction(app: &TestChild, initial: &str, typo: &str, expected: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn PostMessageW(h: Hwnd, msg: u32, w: usize, l: isize) -> i32;
    }
    let h = app.expect(initial);
    let index = initial[..initial.find(typo).unwrap()]
        .encode_utf16()
        .count()
        + 1;
    app.send(h, 0xb1, index, index as isize);
    app.send(app.main, 0x7b, h as usize, -1); // WM_CONTEXTMENU, keyboard origin
    for key in [0x24, 13] {
        // Home, Enter on this application's own hidden menu only.
        app.send(app.main, 0, 0, 0);
        assert_ne!(unsafe { PostMessageW(app.main, 0x100, key, 1) }, 0);
    }
    let after = initial.replacen(typo, expected, 1);
    let h = app.expect(&after);
    assert_ne!(app.send(h, 0x304, 0, 0), 0);
    app.expect(initial);
    println!(
        "PASS keyboard correction ({typo} -> {expected}) and Undo at UTF-16 offset {}",
        index - 1
    );
}
fn sample(exe: &Path, enabled: bool, fast: bool) {
    let d = Profile::create();
    fs::write(
        d.0.join("settings.ini"),
        format!("spelling={}\n", enabled as u8),
    )
    .unwrap();
    let app = TestChild::launch(exe, &d.0, &[]);
    println!("SW_HIDE spelling={}", enabled as u8);
    app.expect("");
    sleep(Duration::from_millis(300));
    measure(&app, "blank");
    let data = "🐟\nhello helllo, привет приввет.";
    app.replace("", data);
    let started = Instant::now();
    for ms in [1500u64, 9800] {
        if (!enabled || fast) && ms > 1500 {
            break;
        }
        sleep(Duration::from_millis(ms).saturating_sub(started.elapsed()));
        measure(
            &app,
            if ms == 1500 {
                "typing +1.5s"
            } else {
                "typing +9.8s"
            },
        );
        app.expect(data);
    }
    let again = if fast {
        data
    } else {
        "🐟\r\nhello helllo, привет приввет!"
    };
    if !fast {
        app.replace(data, again);
        sleep(Duration::from_millis(1500));
        measure(&app, "typing again +1.5s");
        app.expect(again);
    }
    if enabled {
        correction(&app, again, "helllo", "hello");
        correction(&app, again, "приввет", "привет");
    }
    app.close();
    let s = d.restore();
    assert_eq!(s.tabs[0].text, again);
    assert!(s.tabs[0].dirty);
    let prefs = fs::read_to_string(d.0.join("settings.ini")).unwrap();
    assert!(prefs
        .lines()
        .any(|s| s == format!("spelling={}", enabled as u8)));
}
fn main() {
    let path = fs::canonicalize(
        env::args_os()
            .nth(1)
            .expect("provide a folio test executable"),
    )
    .unwrap();
    let fast = env::args().any(|x| x == "--quick");
    sample(&path, false, fast);
    sample(&path, true, fast);
    println!("PASS spelling setting and original text preserved in both isolated sessions");
}
