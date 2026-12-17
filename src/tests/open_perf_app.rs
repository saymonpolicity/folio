//! Synthetic Windows/Wine launch and open/input benchmark. Not physical-display timing.
#![allow(dead_code)]
mod open_fixtures;
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use open_fixtures::{fixture, LARGE_SIZES, SIZES, STYLES};
use std::{
    env,
    ffi::c_void,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};
use storage_gui::*;

const TIMEOUT: u32 = 8_000;

#[repr(C)]
struct CopyData {
    id: usize,
    bytes: u32,
    data: *const u16,
}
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
#[link(name = "user32")]
extern "system" {
    fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
    fn SendMessageTimeoutW(
        h: Hwnd,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        ms: u32,
        out: *mut usize,
    ) -> isize;
    fn ShowWindow(h: Hwnd, how: i32) -> i32;
    fn RedrawWindow(h: Hwnd, update: *const c_void, region: Hwnd, flags: u32) -> i32;
    fn GetClassNameW(h: Hwnd, out: *mut u16, count: i32) -> i32;
    fn GetWindowTextW(h: Hwnd, out: *mut u16, count: i32) -> i32;
    fn GetWindowLongPtrW(h: Hwnd, index: i32) -> isize;
    fn IsWindowVisible(h: Hwnd) -> i32;
    fn SetProcessDpiAwarenessContext(dpi: Hwnd) -> i32;
}
fn pid(h: Hwnd) -> u32 {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut p);
    }
    p
}
fn call(h: Hwnd, owner: u32, msg: u32, w: usize, l: isize, ms: u32) -> Option<usize> {
    assert!(owner != 0 && pid(h) == owner, "synthetic HWND guard");
    let mut out = 0;
    let ok = unsafe { SendMessageTimeoutW(h, msg, w, l, 2, ms, &mut out) };
    (ok != 0).then_some(out)
}
fn read_exact(run: &TestChild, h: Hwnd, known: usize) -> String {
    let len = run.send(h, 0x0e, 0, 0);
    assert_eq!(len, known);
    let mut b = vec![0u16; len + 1];
    let n = run.send(h, 0x0d, b.len(), b.as_mut_ptr() as _);
    assert_eq!(n, len);
    String::from_utf16(&b[..n]).unwrap()
}
fn memory(run: &TestChild) -> (usize, usize) {
    let mut data = Counters {
        cb: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
    let ok = |d: &mut Counters| unsafe { K32GetProcessMemoryInfo(run.handle(), d, d.cb) } != 0;
    if !ok(&mut data) {
        data.cb = (std::mem::size_of::<Counters>() - 16) as u32;
        if !ok(&mut data) {
            return (0, 0);
        }
        data.private_ws = 0; // PROCESS_MEMORY_COUNTERS_EX doesn't report this.
    }
    (data.ws, data.private_ws)
}
#[derive(Copy, Clone)]
struct Sample {
    ack: u128,
    ready: u128,
    paint: Option<u128>,
    input: u128,
    max_ping: u128,
    ping_timeouts: usize,
    after_input_ping: u128,
    after_input_timeouts: usize,
    ws: usize,
    private: usize,
}
fn sample(exe: &Path, expected: &str, bytes: &[u8], wrap: bool, visible: bool) -> Option<Sample> {
    let d = Profile::create();
    let (doc, _) = d.paths();
    fs::write(&doc, bytes).unwrap();
    fs::write(
        d.0.join("settings.ini"),
        format!(
            "theme=2\nspelling=0\nwrap={}\nwindow=40,40,1024,680\n",
            wrap as u8
        ),
    )
    .unwrap();
    let run = TestChild::launch(exe, &d.0, &[]);
    let initial = run.expect("");
    let main = run.main;
    let owner = pid(main);
    if visible {
        unsafe {
            ShowWindow(main, 4);
        } // Test-owned window on the Cloud VM only.
        assert_ne!(unsafe { IsWindowVisible(main) }, 0);
    }
    let base = memory(&run);
    let name: Vec<_> = doc
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .chain(Some(0))
        .collect();
    let message = CopyData {
        id: 0x52544e50,
        bytes: (name.len() * 2) as u32,
        data: name.as_ptr(),
    };
    let done = AtomicBool::new(false);
    let expected_units = expected.encode_utf16().count();
    let start = Instant::now();
    let execute = || {
        let ack = call(main, owner, 0x4a, 0, &message as *const _ as isize, TIMEOUT)?;
        assert_eq!(ack, 1);
        let ack = start.elapsed().as_micros();
        let expected_title = doc.file_name()?.to_string_lossy();
        let mut caption = [0u16; 512];
        // 0.2.7 returns once the native control is ready. Newer releases
        // acknowledge queueing first; don't count that as opening the file.
        let edit = loop {
            if start.elapsed().as_millis() > TIMEOUT as u128 {
                return None;
            }
            let n = unsafe { GetWindowTextW(main, caption.as_mut_ptr(), caption.len() as i32) };
            if n > 0 && String::from_utf16_lossy(&caption[..n as usize]).contains(&*expected_title)
            {
                let edit = run.active();
                if edit != 0 && edit != initial {
                    break edit;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let ready = start.elapsed().as_micros();
        let style = unsafe { GetWindowLongPtrW(edit, -16) };
        assert_eq!(
            style & 0x0080 == 0,
            wrap,
            "requested word-wrap control style"
        );
        let paint = if visible {
            assert_ne!(unsafe { IsWindowVisible(edit) }, 0);
            let ok = unsafe { RedrawWindow(edit, std::ptr::null(), 0, 0x0101) };
            assert_ne!(ok, 0); // RDW_INVALIDATE | RDW_UPDATENOW.
            Some(start.elapsed().as_micros())
        } else {
            None
        };
        call(edit, owner, 0x102, 'Q' as usize, 1, TIMEOUT)?;
        let input = start.elapsed().as_micros();
        Some((ack, ready, paint, input, edit))
    };
    let (opened, (max_ping, ping_timeouts)) = std::thread::scope(|s| {
        let p = s.spawn(|| {
            let (mut max, mut timeouts) = (0, 0);
            while !done.load(Relaxed) {
                let ping = Instant::now();
                if call(main, owner, 0, 0, 0, 750).is_none() {
                    timeouts += 1;
                }
                max = max.max(ping.elapsed().as_micros());
                std::thread::sleep(Duration::from_millis(20));
            }
            (max, timeouts)
        });
        let opened = execute();
        done.store(true, Relaxed);
        (opened, p.join().unwrap())
    });
    let (ack, ready, paint, input, edit) = opened?;
    // Observe the normal checkpoint interval separately, before the test's
    // own full-document WM_GETTEXT would add unrelated UI work.
    let after = Instant::now();
    let (mut after_input_ping, mut after_input_timeouts) = (0, 0);
    while after.elapsed() < Duration::from_millis(1750) {
        let ping = Instant::now();
        if call(main, owner, 0, 0, 0, 750).is_none() {
            after_input_timeouts += 1;
        }
        after_input_ping = after_input_ping.max(ping.elapsed().as_micros());
        std::thread::sleep(Duration::from_millis(20));
    }
    let (ws, private) = memory(&run);
    let mut name_of_control = [0u16; 32];
    let n = unsafe { GetClassNameW(edit, name_of_control.as_mut_ptr(), 32) };
    assert!(n > 0);
    let class = String::from_utf16_lossy(&name_of_control[..n as usize]);
    let observed = read_exact(&run, edit, expected_units + 1);
    assert_eq!(
        observed.strip_prefix('Q'),
        Some(expected),
        "first input followed by the entire synthetic document"
    );
    run.close();
    let stored = d.restore();
    assert_eq!(stored.tabs.len(), 1);
    assert_eq!(stored.tabs[0].text, observed);
    assert_eq!(
        fs::read(&doc).unwrap(),
        bytes,
        "opening and logging a draft must not alter the document"
    );
    let ms = |t: u128| t as f64 / 1000.;
    println!(
        "sample class={class} ack={:.3}ms editor_ready={:.3}ms paint_ms={:?} input={:.3}ms ping_max={:.3}ms ping_timeouts={ping_timeouts} after_input_ping={:.3}ms after_input_timeouts={after_input_timeouts} WS={ws} private_WS={private} blank_WS={} blank_private_WS={}",
        ms(ack), ms(ready), paint.map(ms), ms(input), ms(max_ping), ms(after_input_ping), base.0, base.1
    );
    Some(Sample {
        ack,
        ready,
        paint,
        input,
        max_ping,
        ping_timeouts,
        after_input_ping,
        after_input_timeouts,
        ws,
        private,
    })
}
fn metric(samples: &[Sample], choose: impl Fn(&Sample) -> u128) -> (f64, f64) {
    let mut v: Vec<_> = samples.iter().map(choose).collect();
    v.sort_unstable();
    let p = |n: usize| v[(v.len() * n).div_ceil(100) - 1] as f64 / 1000.;
    (p(50), p(95))
}
fn main() {
    let mut args = env::args_os().skip(1);
    let exe: PathBuf = fs::canonicalize(args.next().expect("folio executable")).unwrap();
    let mut args = args.map(|s| s.into_string().unwrap());
    let reps = args
        .next()
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(1)
        .clamp(1, 100);
    let size_filter = args.next().map(|s| s.parse::<usize>().unwrap());
    let style_filter = args.next();
    let wrap_filter = args.next();
    let encoding_filter = args.next();
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
    let visible = env::var_os("FOLIO_BENCH_VM_DISPLAY").is_some();
    println!("visible test window={visible}; paint=request completion, not display FPS");
    let sizes = if std::env::var_os("FOLIO_BENCH_LARGE").is_some()
        || size_filter.is_some_and(|s| LARGE_SIZES.contains(&s))
    {
        LARGE_SIZES
    } else {
        SIZES
    };
    for size in sizes {
        if size_filter.is_some_and(|x| x != size) {
            continue;
        }
        for style in STYLES {
            if style_filter
                .as_deref()
                .is_some_and(|x| x != "all" && x != style)
            {
                continue;
            }
            for wrap in [true, false] {
                if wrap_filter
                    .as_deref()
                    .is_some_and(|x| x != "all" && (x == "wrap") != wrap)
                {
                    continue;
                }
                for utf16 in [false, true] {
                    if encoding_filter
                        .as_deref()
                        .is_some_and(|x| x != "all" && (x == "utf16") != utf16)
                    {
                        continue;
                    }
                    let (expected, bytes) = fixture(size, style, utf16);
                    let mut data = vec![];
                    for _ in 0..reps {
                        let Some(v) = sample(&exe, &expected, &bytes, wrap, visible) else {
                            println!("censored bytes={} style={style} utf16={utf16} wrap={wrap} deadline={TIMEOUT}ms successes={}",bytes.len(),data.len());
                            break;
                        };
                        data.push(v);
                    }
                    if !data.is_empty() {
                        let paint = visible.then(|| metric(&data, |s| s.paint.unwrap()));
                        println!(
                            "summary bytes={} style={style} utf16={utf16} wrap={wrap} counts={} ack_p50_p95_ms={:?} editor_ready_p50_p95_ms={:?} paint_p50_p95_ms={:?} input_p50_p95_ms={:?} ping_max_p50_p95_ms={:?} ping_timeouts={} post_input_ping_p50_p95_ms={:?} post_input_timeouts={} max_sample_idle_WS={} max_sample_idle_private_WS={}",
                            bytes.len(), data.len(), metric(&data, |s| s.ack),
                            metric(&data, |s| s.ready), paint, metric(&data, |s| s.input),
                            metric(&data, |s| s.max_ping),
                            data.iter().map(|s| s.ping_timeouts).sum::<usize>(),
                            metric(&data, |s| s.after_input_ping),
                            data.iter().map(|s| s.after_input_timeouts).sum::<usize>(),
                            data.iter().map(|s| s.ws).max().unwrap(),
                            data.iter().map(|s| s.private).max().unwrap()
                        );
                    }
                }
            }
        }
    }
}
