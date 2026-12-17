//! Synthetic timed storage-only opens for a same-machine A/B, not GUI latency.
#![allow(dead_code, unused_imports)]
mod open_fixtures;
#[path = "../src/storage.rs"]
mod storage;
use open_fixtures::{fixture, LARGE_SIZES, SIZES, STYLES};
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

fn main() {
    let mut options = std::env::args().skip(1);
    let repetitions = options
        .next()
        .map(|s| s.parse::<usize>().expect("numeric repetition count"))
        .unwrap_or(25)
        .clamp(5, 1_000);
    let large = options.next().is_some_and(|o| o == "large");
    let only_bytes = options.next().map(|o| o.parse::<usize>().expect("bytes"));
    let only_style = options.next();
    let only_codec = options.next();
    let temp = std::env::temp_dir().join(format!(
        "folio-storage-perf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&temp).unwrap();
    struct PathGuard(PathBuf);
    impl Drop for PathGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("input.txt"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let fresh = PathGuard(temp);
    let path = fresh.0.join("input.txt");
    println!("bytes\tshape\tencoding\trepetitions\tstorage_p50_ms\tstorage_p95_ms");
    let sizes = if large { LARGE_SIZES } else { SIZES };
    for size in sizes {
        if only_bytes.is_some_and(|n| size != n) {
            continue;
        }
        for style in STYLES {
            if only_style
                .as_deref()
                .is_some_and(|wanted| wanted != "all" && style != wanted)
            {
                continue;
            }
            for utf16 in [false, true] {
                if only_codec
                    .as_deref()
                    .is_some_and(|wanted| wanted != "all" && (wanted == "utf16") != utf16)
                {
                    continue;
                }
                let (expected, raw) = fixture(size, style, utf16);
                fs::write(&path, raw).unwrap();
                let mut times = Vec::with_capacity(repetitions);
                for i in 0..repetitions + 2 {
                    let at = Instant::now();
                    let tab = black_box(storage::open(&path).unwrap());
                    let d = at.elapsed().as_secs_f64() * 1000.;
                    if i >= 2 {
                        times.push(d);
                    }
                    assert_eq!(
                        tab.encoding,
                        if utf16 {
                            storage::Encoding::Utf16Le
                        } else {
                            storage::Encoding::Utf8
                        }
                    );
                    assert_eq!(tab.text, expected);
                }
                times.sort_unstable_by(f64::total_cmp);
                let p = |n: usize| times[(repetitions * n).div_ceil(100) - 1];
                println!(
                    "{size}\t{style}\t{}\t{repetitions}\t{:.3}\t{:.3}",
                    if utf16 { "UTF16LE" } else { "UTF8" },
                    p(50),
                    p(95)
                );
            }
        }
    }
}
