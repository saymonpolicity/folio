//! Storage-only time and Linux RSS of an atomic synthetic checkpoint.
#![allow(dead_code, unused_imports)]
#[path = "../src/storage.rs"]
mod storage;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
use storage::{Session, SessionStore, Tab};

fn hwm() -> usize {
    fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|s| s.strip_prefix("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn write(input: &Path, output: &Path) {
    let mut named = storage::open(input).unwrap();
    named.dirty = true;
    named.selection = (72_524, 72_525);
    named.first_line = 2_036;
    named.markdown = 1;
    let draft = Tab {
        text: "Draft Ж😀\r\nmore\r\n".into(),
        dirty: true,
        ..Tab::default()
    };
    let docs = Session {
        tabs: vec![named, draft],
        active: 1,
    };
    let store = SessionStore::acquire(output).unwrap();
    let before = hwm();
    let at = Instant::now();
    store.save(&docs).unwrap();
    let ms = at.elapsed().as_secs_f64() * 1000.;
    let after = hwm();
    println!("bytes={} session_active={} before_peak_kib={before} after_peak_kib={after} checkpoint_ms={ms:.3}",
        fs::metadata(input).unwrap().len(), docs.active);
    let recovered = store.load().unwrap();
    assert!(recovered == docs);
}
fn main() {
    let mut a = std::env::args_os().skip(1);
    let input = PathBuf::from(a.next().expect("synthetic fixture"));
    let output = PathBuf::from(a.next().expect("fresh synthetic profile"));
    assert!(!output.exists());
    write(&input, &output);
}
