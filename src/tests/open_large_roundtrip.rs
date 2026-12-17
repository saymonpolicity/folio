//! Large, synthetic data-path integration test. No window, profile, or real file.
//! Exercises the actual worker, prepared buffer, draft checkpoint and Save As.
#![allow(dead_code, unused_imports)]
mod open_fixtures;
#[path = "../src/storage.rs"]
mod storage;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::PathBuf,
    sync::mpsc::sync_channel,
    time::{Duration, Instant},
};
use storage::{
    opening::{Done, OpenQueue},
    Encoding, Session, SessionStore, SessionWriter,
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "folio-large-roundtrip-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        // This path was constructed for, and uniquely created by, this test.
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn check_same(mut lhs: impl Read, mut rhs: impl Read) {
    let (mut a, mut b) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    // Read through independent adapters which fill buffers to the end; don't
    // mistake a short filesystem read for a different document.
    loop {
        let n = fill(&mut lhs, &mut a);
        let m = fill(&mut rhs, &mut b);
        assert_eq!(n, m, "round-trip byte count");
        if n == 0 {
            break;
        }
        assert!(a[..n] == b[..m], "round-trip byte content");
    }
}
fn fill(r: &mut impl Read, mut b: &mut [u8]) -> usize {
    let len = b.len();
    while !b.is_empty() {
        match r.read(b) {
            Ok(0) => break,
            Ok(n) => b = &mut b[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => panic!("{e}"),
        }
    }
    len - b.len()
}
fn roundtrip(size: usize, shape: &str, utf16: bool) {
    let d = Scratch::new();
    let original = d.0.join("Исходный 🍏.txt");
    let destination = d.0.join("Результат.txt");
    let (mut expected, raw) = open_fixtures::fixture(size, shape, utf16);
    fs::write(&original, raw).unwrap();
    let mut q = OpenQueue::default();
    assert!(q.enqueue(vec![original.clone()]));
    let req = q.next().unwrap();
    let (signal, wait) = sync_channel(0);
    let at = Instant::now();
    assert!(q
        .start(req, move || {
            signal.send(()).unwrap();
        })
        .is_ok());
    wait.recv_timeout(Duration::from_secs(20))
        .expect("waiting for synthetic file");
    let Done::Open(_, result) = q.poll().unwrap() else {
        panic!("unexpected cancellation")
    };
    let opened_ms = at.elapsed().as_secs_f64() * 1000.;
    let prepared = result.unwrap();
    assert!(prepared.tab.text == expected);
    assert!(
        prepared
            .native
            .iter()
            .copied()
            .eq(expected.encode_utf16().chain(Some(0))),
        "all native code units"
    );
    let expected_encoding = if utf16 {
        Encoding::Utf16Le
    } else {
        Encoding::Utf8
    };
    assert_eq!(prepared.tab.encoding, expected_encoding);
    let prefix = "Ж😀";
    let pos = prefix.encode_utf16().count() as u32;
    let mut edited = prepared.tab;
    drop(prepared.native);
    let profile = d.0.join("session");
    let mut writer = SessionWriter::new(SessionStore::acquire(&profile).unwrap());
    let previous = Session {
        tabs: vec![edited.clone()],
        active: 0,
    };
    let at = Instant::now();
    writer.start(previous).unwrap();
    let background_ms = at.elapsed().as_secs_f64() * 1000.;
    edited.text = format!("{prefix}{}", edited.text.as_str()).into();
    edited.dirty = true;
    edited.selection = (pos, pos);
    expected.insert_str(0, prefix);
    let mut session = Session {
        tabs: vec![edited],
        active: 0,
    };
    let at = Instant::now();
    writer.save_now(&session).unwrap();
    let checkpoint_ms = at.elapsed().as_secs_f64() * 1000.;
    drop(writer);
    let store = SessionStore::acquire(&profile).unwrap();
    let loaded = store.load().unwrap();
    assert!(loaded == session, "full session round-trip");
    drop(loaded);
    assert!(session.tabs[0].text == expected);
    assert_eq!(session.tabs[0].path.as_deref(), Some(original.as_path()));
    assert_eq!(fs::metadata(&original).unwrap().len(), size as u64);
    storage::save(&mut session.tabs[0], &destination, false).unwrap();
    let mut out = File::open(&destination).unwrap();
    let mut old = File::open(&original).unwrap();
    if utf16 {
        let mut bom = [0; 2];
        out.read_exact(&mut bom).unwrap();
        assert_eq!(bom, [0xff, 0xfe]);
        old.read_exact(&mut bom).unwrap();
        assert_eq!(bom, [0xff, 0xfe]);
    }
    let encoded: Vec<_> = if utf16 {
        prefix.encode_utf16().flat_map(u16::to_le_bytes).collect()
    } else {
        prefix.as_bytes().to_vec()
    };
    let mut prefix_out = vec![0; encoded.len()];
    out.read_exact(&mut prefix_out).unwrap();
    assert_eq!(encoded, prefix_out);
    check_same(out, old);
    assert_eq!(session.tabs[0].path.as_deref(), Some(destination.as_path()));
    assert!(!session.tabs[0].dirty);
    drop(store);
    println!("PASS {size} bytes {shape} {expected_encoding:?}: worker to UTF-16 ready={opened_ms:.2} ms; queued={background_ms:.2} ms; final checkpoint={checkpoint_ms:.2} ms; content, draft, separate save, identical original body");
}
fn main() {
    for size in open_fixtures::LARGE_SIZES {
        roundtrip(size, "rows", false);
        roundtrip(size, "unbroken", true);
    }
}
