//! Optional Windows UI integration. No input to the desktop or another app.
//! Usage: rustc --edition 2021 tests\scroll_wheel.rs -o tests\scroll-wheel.exe
//! tests\scroll-wheel.exe <path to a locally built folio.exe>
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{
    env,
    ffi::c_void,
    fs,
    thread::sleep,
    time::{Duration, Instant},
};
use storage_gui::*;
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
#[repr(C)]
#[derive(Default)]
struct Mem {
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
#[link(name = "user32")]
extern "system" {
    fn GetScrollInfo(h: Hwnd, bar: i32, s: *mut Info) -> i32;
    fn GetGuiResources(h: *mut c_void, kind: u32) -> u32;
    fn SystemParametersInfoW(action: u32, b: u32, p: *mut i32, flags: u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn K32GetProcessMemoryInfo(h: *mut c_void, c: *mut Mem, cb: u32) -> i32;
}
fn sys(action: u32) -> i32 {
    let mut v = 0;
    assert_ne!(unsafe { SystemParametersInfoW(action, 0, &mut v, 0) }, 0);
    v
}
fn info(h: Hwnd) -> Info {
    let mut i = Info {
        size: std::mem::size_of::<Info>() as _,
        mask: 7,
        ..Default::default()
    };
    assert_ne!(unsafe { GetScrollInfo(h, 1, &mut i) }, 0);
    i
}
fn mem(app: &TestChild, when: &str) -> u32 {
    let mut m = Mem {
        cb: std::mem::size_of::<Mem>() as _,
        ..Default::default()
    };
    let gdi = unsafe {
        assert_ne!(K32GetProcessMemoryInfo(app.handle(), &mut m, m.cb), 0);
        GetGuiResources(app.handle(), 0)
    };
    println!(
        "{when}: private WS={} private bytes={} WS={} GDI={gdi}",
        m.private_ws, m.private, m.ws
    );
    gdi
}
fn scroll(a: &TestChild, h: Hwnd, d: i16, modifiers: usize) {
    a.send(h, 0x20a, ((d as u16 as usize) << 16) | modifiers, 0);
}
fn trace(a: &TestChild, h: Hwnd, deltas: &[i16], log: bool) -> Vec<i32> {
    let start = Instant::now();
    let mut seen = vec![info(h).pos];
    let mut changes = vec![];
    for &d in deltas {
        scroll(a, h, d, 0);
    }
    let mut inspect = log;
    while start.elapsed() < Duration::from_millis(350) {
        let pos = info(h).pos;
        if inspect && start.elapsed() >= Duration::from_millis(80) {
            mem(a, "in motion");
            inspect = false
        }
        if Some(&pos) != seen.last() {
            seen.push(pos);
            changes.push((start.elapsed().as_millis(), pos));
        }
        sleep(Duration::from_millis(2));
    }
    if log {
        println!(
            "delta={deltas:?} start={} (ms,native units)={changes:?}",
            seen[0]
        )
    }
    assert!(
        seen.windows(2).all(|p| if deltas[0] < 0 {
            p[1] >= p[0]
        } else {
            p[1] <= p[0]
        }),
        "non-monotonic {seen:?}"
    );
    seen
}
fn main() {
    let path = fs::canonicalize(env::args_os().nth(1).expect("path to folio.exe")).unwrap();
    let lines = sys(104);
    let motion = sys(0x1042);
    println!("wheel lines={lines}; animations={motion}");
    assert!(
        (1..=10).contains(&lines) && motion != 0,
        "test requires ordinary wheel settings and animations, no settings were changed"
    );
    let d = Profile::create();
    let a = TestChild::launch(&path, &d.0, &[]);
    let data = (0..750)
        .map(|i| format!("line {i:03} — шаг, emoji 🍏.\r\n"))
        .collect::<String>();
    sleep(Duration::from_millis(150));
    a.replace("", &data);
    a.expect(&data);
    for rich in [false, true] {
        if rich {
            a.command(40021);
        }
        let h = a.active_class(if rich { "RICHEDIT50W" } else { "EDIT" });
        assert_ne!(h, 0);
        a.send(h, 0xb1, 1, 6);
        a.send(h, 0xb6, 0, -12000);
        a.send(h, 0xb6, 0, 75);
        sleep(Duration::from_millis(150));
        let start = info(h);
        let sel = a.send(h, 0xb0, 0, 0);
        assert_eq!(sel, 1 | (6 << 16));
        println!("rich={rich} initial={start:?}");
        mem(&a, "before");
        let t = trace(&a, h, &[-120], true);
        let step = t.last().unwrap() - start.pos;
        assert!(step > 0);
        if !rich {
            assert_eq!(step, lines);
        } else {
            assert!(step >= lines * 6);
        }
        assert!(
            t.len() >= lines.min(3) as usize + 1,
            "instantaneous change: {t:?}"
        );
        let initial = info(h).pos;
        let base = mem(&a, "first rest");
        for (ds, n) in [
            (vec![-60; 2], 1),
            (vec![-30; 4], 1),
            (vec![-15; 8], 1),
            (vec![-120, -60, -60], 2),
            (vec![-120; 10], 10),
            (vec![120; 10], -10),
        ] {
            let t = trace(&a, h, &ds, false);
            assert_eq!(
                t.last().unwrap() - t[0],
                n * step,
                "distance {ds:?} at {t:?}"
            );
            println!("PASS {ds:?}: {} units", n * step)
        }
        assert_eq!(info(h).pos - initial, 5 * step);
        assert_eq!(a.send(h, 0xb0, 0, 0), sel);
        // Keep the half-line remainder over a full stop. An EDIT scroll
        // position is integral rows, a RichEdit one is integral pixels.
        let half = trace(&a, h, &[-120, -60], false);
        let delta = half.last().unwrap() - half[0];
        assert!((2 * delta - 3 * step).abs() <= 1);
        let next = trace(&a, h, &[-60], false);
        assert_eq!(next.last().unwrap() - half[0], 2 * step);
        println!(
            "PASS mixed 1.5 then 0.5: {delta} + {} units",
            2 * step - delta
        );
        let before = info(h).pos;
        for _ in 0..8 {
            scroll(&a, h, -120, 0)
        }
        sleep(Duration::from_millis(55));
        let mid = info(h).pos;
        assert!(mid > before);
        scroll(&a, h, 120, 0);
        sleep(Duration::from_millis(310));
        let end = info(h).pos;
        println!("reverse before={before}, middle={mid}, end={end}");
        assert!(end < mid && (mid - end - step).abs() <= if rich { step / 3 } else { 1 });
        scroll(&a, h, -120, 0);
        sleep(Duration::from_millis(24));
        a.send(h, 0xb6, 0, 6);
        let after = info(h).pos;
        sleep(Duration::from_millis(320));
        assert_eq!(info(h).pos, after, "explicit line scroll must cancel");
        a.send(h, 0xb6, 0, -12000);
        let top = trace(&a, h, &[120], false);
        assert_eq!(top, vec![0]);
        let first = trace(&a, h, &[-120], false);
        assert_eq!(*first.last().unwrap(), step);
        {
            a.send(h, 0x115, 7, 0); // WM_VSCROLL: SB_BOTTOM
            let last = info(h);
            let bottom = trace(&a, h, &[-120], false);
            println!("bottom={last:?}, outward={bottom:?}");
            assert_eq!(last.pos, last.max + i32::from(!rich) - last.page as i32);
            assert_eq!(bottom, vec![last.pos]);
            let up = trace(&a, h, &[120], false);
            assert_eq!(*up.last().unwrap(), last.pos - step);
        }
        println!("PASS wheel boundaries");
        let now = mem(&a, "last rest");
        assert!(now <= base + 3, "GDI leak: {base} -> {now}");
        assert_eq!(a.send(h, 0xb0, 0, 0), sel);
        println!("PASS no selection drift, manual interruption, no GDI growth");
    }
    a.command(40021);
    a.expect(&data);
    let h = a.active_class("EDIT");
    let page = info(h).page;
    scroll(&a, h, 120, 8);
    sleep(Duration::from_millis(120));
    let zoomed = info(h).page;
    println!("Ctrl+wheel: nPage {page} -> {zoomed}");
    assert!(zoomed < page);
    a.command(40018);
    assert_eq!(info(h).page, page);
    a.expect(&data);
    a.close();
    let s = d.restore();
    assert_eq!(s.tabs.len(), 1);
    assert_eq!(s.tabs[0].text, data);
    println!("PASS source and session unchanged");
}
