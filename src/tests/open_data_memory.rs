//! One synthetic, regular file per process, Linux only. Sample the data layer
//! plus the separately prepared UTF-16 payload, not folio or Windows memory.
#![allow(dead_code, unused_imports)]
#[path = "../src/storage.rs"]
mod storage;
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

#[cfg(target_os = "linux")]
fn rss() -> (usize, usize) {
    let text = fs::read_to_string("/proc/self/status").unwrap();
    let value = |key| {
        text.lines()
            .find_map(|l| {
                l.strip_prefix(key)?
                    .split_whitespace()
                    .next()?
                    .parse::<usize>()
                    .ok()
            })
            .unwrap()
    };
    (value("VmRSS:"), value("VmHWM:"))
}

#[cfg(target_os = "linux")]
fn main() {
    let p = PathBuf::from(std::env::args_os().nth(1).expect("synthetic file"));
    let size = fs::metadata(&p).unwrap().len();
    let before = rss();
    let at = Instant::now();
    let t = storage::open(&p).unwrap();
    let read = at.elapsed().as_secs_f64() * 1000.;
    let decoded = rss();
    let at = Instant::now();
    // Same exact-sized transient transfer buffer as the Win32 foreground path,
    // but neither the native control's internal copy nor layout is present.
    #[cfg(folio_fast_unit_count)]
    let count = storage::opening::utf16_len(&t.text);
    #[cfg(not(folio_fast_unit_count))]
    let count = t.text.encode_utf16().count();
    let mut native = Vec::with_capacity(count + 1);
    native.extend(t.text.encode_utf16());
    native.push(0);
    black_box(&native);
    let prep = at.elapsed().as_secs_f64() * 1000.;
    let both = rss();
    assert_eq!(native.len(), count + 1);
    assert_eq!(native.last(), Some(&0));
    assert!(!t.text.is_empty());
    println!(
        "bytes={size} encoding={:?} normalized_utf8={} native_utf16={} open_ms={read:.3} prepare_ms={prep:.3} start_rss_kib={} decoded_rss_kib={} decoded_peak_kib={} prepared_rss_kib={} prepared_peak_kib={}",
        t.encoding, t.text.len(), native.len() * 2, before.0, decoded.0, decoded.1, both.0, both.1
    );
}
#[cfg(not(target_os = "linux"))]
fn main() {
    panic!("Linux process data-layer memory probe only");
}
