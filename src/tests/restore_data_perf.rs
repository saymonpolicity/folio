//! Read an already seeded synthetic session; Linux only. No Windows GUI timing.
#![allow(dead_code, unused_imports)]
#[path = "../src/storage.rs"]
mod storage;
use std::{fs, path::PathBuf, time::Instant};
fn peak() -> usize {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn main() {
    let p = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("isolated synthetic profile"),
    );
    let bytes = fs::metadata(p.join("session-v1.bin")).unwrap().len();
    let store = storage::SessionStore::acquire(&p).unwrap();
    let before = peak();
    let at = Instant::now();
    let s = store.load().unwrap();
    let restore_ms = at.elapsed().as_secs_f64() * 1000.;
    assert_eq!(s.active, 1);
    assert!(s.tabs[0].dirty);
    assert_eq!(s.tabs[0].selection, (72_524, 72_525));
    assert_eq!(s.tabs[0].first_line, 2_036);
    assert_eq!(s.tabs[1].text, "Draft Ж😀\r\nmore\r\n");
    println!(
        "bytes={bytes} restore_ms={restore_ms:.3} start_peak_kib={before} final_peak_kib={}",
        peak()
    );
}
