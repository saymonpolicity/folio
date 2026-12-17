//! Optional Windows x64 smoke test. Build as a standalone binary, not --test:
//! rustc --edition 2021 tests/storage_app.rs -o tests/storage-app.exe
//! tests/storage-app.exe target/release/folio.exe
//! Only ever messages the exact process it created, with a unique local profile.
//! Nothing is sent to the system clipboard, keyboard, mouse, or a foreground window.
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{env, fs, path::Path};
use storage::{Session, SessionStore, Tab};
use storage_gui::*;

const NAMED: &str = "Линия 1\r\n☃ Тест в UTF-8\r\n🙂";
const UNTITLED: &str = "Черновик без имени\r\n🍏 Hello!";
fn confirm(session: &Session, a: &Path, b: &Path, active: usize, untitled: &str) {
    assert_eq!(
        session.tabs.len(),
        3,
        "Expected two named tabs and one untitled"
    );
    assert_eq!(session.active, active);
    let tabs = &session.tabs;
    assert_eq!(tabs[0].path.as_deref(), Some(a));
    assert!(!tabs[0].dirty);
    assert_eq!(tabs[0].text, "First\r\nfile");
    assert_eq!(tabs[1].path.as_deref(), Some(b));
    assert_eq!(tabs[1].text, NAMED);
    assert!(tabs[1].dirty);
    assert_eq!(tabs[2].path, None);
    assert!(tabs[2].dirty);
    assert_eq!(tabs[2].text, untitled);
    assert_eq!(fs::read(a).unwrap(), b"First\nfile");
    assert_eq!(fs::read(b).unwrap(), b"Original\n");
}
fn seeded(exe: &Path) {
    let d = Profile::create();
    let (a, b) = d.paths();
    let mut second = storage::open(&b).unwrap();
    second.text = NAMED.into();
    second.dirty = true;
    let mut initial = Session {
        tabs: vec![
            storage::open(&a).unwrap(),
            second,
            Tab {
                text: "Replace me".into(),
                dirty: true,
                ..Tab::default()
            },
        ],
        active: 2,
    };
    SessionStore::acquire(&d.0).unwrap().save(&initial).unwrap();
    let run = TestChild::launch(exe, &d.0, &[]);
    let h = run.replace("Replace me", UNTITLED);
    run.send(h, 0xb1, 1, 5);
    run.close();
    let saved = d.restore();
    confirm(&saved, &a, &b, 2, UNTITLED);
    assert_eq!(saved.tabs[2].selection, (1, 5));
    let run = TestChild::launch(exe, &d.0, &[]);
    run.expect(UNTITLED);
    run.close();
    initial = d.restore();
    confirm(&initial, &a, &b, 2, UNTITLED);
    assert_eq!(initial.tabs[2].selection, (1, 5));
    println!("PASS seeded: native EDIT, named + untitled dirty drafts, order, active tab, selection, second launch, untouched originals");
}
fn from_args(exe: &Path) {
    let d = Profile::create();
    let (a, b) = d.paths();
    let run = TestChild::launch(exe, &d.0, &[&a, &b]);
    run.replace("Original\r\n", NAMED);
    run.command(NEW);
    run.replace("", UNTITLED);
    run.command(PREVIOUS);
    run.expect(NAMED);
    run.close();
    confirm(&d.restore(), &a, &b, 1, UNTITLED);

    let run = TestChild::launch(exe, &d.0, &[]);
    run.expect(NAMED);
    run.command(NEXT);
    run.expect(UNTITLED);
    run.command(NEXT);
    run.expect("First\r\nfile");
    run.command(PREVIOUS);
    run.expect(UNTITLED);
    run.close();
    confirm(&d.restore(), &a, &b, 2, UNTITLED);

    let run = TestChild::launch(exe, &d.0, &[]);
    run.expect(UNTITLED);
    run.command(PREVIOUS);
    run.expect(NAMED);
    run.command(SAVE);
    run.close();
    let saved = d.restore();
    assert_eq!(
        fs::read_to_string(&b).unwrap(),
        NAMED.replace("\r\n", "\n"),
        "Explicit Save must retain original LF"
    );
    assert_eq!(saved.tabs.len(), 3);
    assert!(!saved.tabs[1].dirty && saved.tabs[2].dirty);
    assert_eq!(fs::read(&a).unwrap(), b"First\nfile");
    println!("PASS argv: both real source paths, native EDIT, New/Previous/Next, persistence over three launches, explicit Save keeps LF");
}
fn long_selection_and_scroll(exe: &Path) {
    let d = Profile::create();
    let line = "0123456789 abcdefghij 👾\r\n";
    let text = line.repeat(3500);
    let selection_start = (line.encode_utf16().count() * 2800 + 3) as u32;
    assert!(selection_start > 65535);
    let session = Session {
        tabs: vec![Tab {
            text: text.clone().into(),
            dirty: true,
            ..Tab::default()
        }],
        active: 0,
    };
    SessionStore::acquire(&d.0).unwrap().save(&session).unwrap();
    let run = TestChild::launch(exe, &d.0, &[]);
    let h = run.expect(&text);
    run.send(
        h,
        0xb1,
        selection_start as usize,
        (selection_start + 6) as isize,
    );
    let pos = run.send(h, 0xce, 0, 0) as isize; // EM_GETFIRSTVISIBLELINE
    run.send(h, 0xb6, 0, 2796 - pos); // EM_LINESCROLL
    let actual = run.send(h, 0xce, 0, 0);
    assert!(actual >= 2700, "Test needs a nonzero scroll position");
    run.close();
    let restored = d.restore();
    assert_eq!(
        restored.tabs[0].selection,
        (selection_start, selection_start + 6)
    );
    assert_eq!(restored.tabs[0].first_line, actual as i32);
    let run = TestChild::launch(exe, &d.0, &[]);
    let h = run.expect(&text);
    assert_eq!(
        run.send(h, 0xce, 0, 0),
        actual,
        "Initial scroll position on second launch"
    );
    run.close();
    assert_eq!(
        d.restore(),
        restored,
        "Selection must survive a second close"
    );
    println!("PASS long selection: real UTF-16 selection above 65535 and restored first visible line {actual}");
}

fn multiple_instances(exe: &Path) {
    let d = Profile::create();
    let first = TestChild::launch(exe, &d.0, &[]);
    first.replace("", "One");
    assert_eq!(
        SessionStore::acquire(&d.0).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    let second = TestChild::instance(exe, &d.0, &[], true);
    second.replace("", "Two");
    second.close();
    first.close();
    let merged = TestChild::launch(exe, &d.0, &[]);
    merged.expect("One");
    merged.command(NEXT);
    merged.expect("Two");
    merged.close();
    let snapshot = d.restore();
    assert_eq!(snapshot.tabs.len(), 2);
    assert_eq!(snapshot.tabs[0].text, "One");
    assert_eq!(snapshot.tabs[1].text, "Two");
    assert!(snapshot.tabs.iter().all(|t| t.dirty));
    let again = TestChild::launch(exe, &d.0, &[]);
    again.expect("Two");
    again.close();
    assert_eq!(
        d.restore(),
        snapshot,
        "Secondary tabs must not be duplicated"
    );
    println!("PASS simultaneous instances: lock, isolated drafts, one-time merge on restart");
}

fn find_and_replace(exe: &Path) {
    let d = Profile::create();
    let run = TestChild::launch(exe, &d.0, &[]);
    let before = "A😀\r\nЁж! 🙂ЁЖ";
    let after = "A😀\r\n🍏! 🙂🍏";
    let h = run.replace("", before);
    run.send(h, 0xb1, 0, 0);
    run.command(40005); // Find
    let panel = run.child(run.main, "folio.Panel.v1", 102);
    let query = run.child(panel, "EDIT", 103);
    run.set_input(query, "ёж");
    for (start, end) in [(5usize, 7usize), (11, 13), (5, 7)] {
        run.command(40014); // Find next
                            // Packed return sufficient here: both indices are well below 65535.
        let sel = run.send(h, 0xb0, 0, 0);
        assert_eq!(
            (sel & 0xffff, sel >> 16),
            (start, end),
            "Find, next and wrap use native UTF-16 offsets"
        );
    }
    run.command(40006); // Replace
    let substitute = run.child(panel, "EDIT", 104);
    run.set_input(query, "ёж");
    run.set_input(substitute, "🍏");
    run.command(40015); // Replace all
    run.expect(after);
    run.command(40016); // Close find
    assert_ne!(
        run.send(h, 0x0304, 0, 0),
        0,
        "Native Undo must be available"
    ); // WM_UNDO
    run.expect(before);
    run.replace(before, after);
    run.close();
    let session = d.restore();
    assert_eq!(session.tabs.len(), 1);
    assert_eq!(session.tabs[0].text, after);
    assert!(session.tabs[0].dirty);
    println!("PASS find/replace: UTF-16 indices, Cyrillic case, native panel, wrapping, Replace All, Undo, session");
}

fn files_changed_on_disk(exe: &Path) {
    let d = Profile::create();
    let (clean, dirty) = d.paths();
    let gone = d.0.join("removed.txt");
    fs::write(&gone, "Recover me").unwrap();
    let mut draft = storage::open(&dirty).unwrap();
    draft.text = NAMED.into();
    draft.dirty = true;
    let snapshot = Session {
        tabs: vec![
            storage::open(&gone).unwrap(),
            draft,
            // Same path and stamp as the preceding edited tab, as may happen
            // when sessions from two different windows have been merged.
            storage::open(&dirty).unwrap(),
            storage::open(&clean).unwrap(),
        ],
        active: 3,
    };
    SessionStore::acquire(&d.0)
        .unwrap()
        .save(&snapshot)
        .unwrap();
    fs::remove_file(&gone).unwrap();
    fs::write(&dirty, "Changed on disk").unwrap();
    fs::write(&clean, "Other\nfile").unwrap(); // same length as First\nfile
    let run = TestChild::launch(exe, &d.0, &[]);
    // The refreshed active tab is last in the queue. Its content is also a
    // completion signal for the previous missing-file and conflict checks.
    run.expect("Other\r\nfile");
    run.command(PREVIOUS);
    run.expect("Changed on disk");
    run.command(PREVIOUS);
    run.expect(NAMED);
    run.command(PREVIOUS);
    run.expect("Recover me");
    run.close();
    let restored = d.restore();
    assert_eq!(restored.tabs.len(), 4);
    assert_eq!(restored.tabs[0].text, "Recover me");
    assert!(
        restored.tabs[0].dirty,
        "The missing original needs a recovered draft"
    );
    assert_eq!(restored.tabs[1].text, NAMED);
    assert!(restored.tabs[1].dirty);
    assert_eq!(restored.tabs[2].text, "Changed on disk");
    assert!(!restored.tabs[2].dirty);
    assert_eq!(restored.tabs[3].text, "Other\r\nfile");
    assert!(!restored.tabs[3].dirty);
    assert!(!gone.exists());
    assert_eq!(fs::read_to_string(&dirty).unwrap(), "Changed on disk");
    assert_eq!(fs::read_to_string(&clean).unwrap(), "Other\nfile");

    // A user edits a formerly clean buffer while the refresh may still be pending.
    // The second updated document acts as a fence; no guessed sleep is needed.
    let initial = Session {
        tabs: vec![
            storage::open(&clean).unwrap(),
            storage::open(&dirty).unwrap(),
        ],
        active: 0,
    };
    {
        let store = SessionStore::acquire(&d.0).unwrap();
        store.load().unwrap();
        store.save(&initial).unwrap();
    }
    fs::write(&clean, "New data").unwrap();
    fs::write(&dirty, "Done").unwrap();
    let run = TestChild::launch(exe, &d.0, &[]);
    let h = run.active();
    run.send(h, 0xb1, 0, -1);
    let draft = wide("I am typing");
    run.send(h, 0xc2, 1, draft.as_ptr() as isize);
    run.command(NEXT);
    run.expect("Done");
    run.command(PREVIOUS);
    run.expect("I am typing");
    run.close();
    let restored = d.restore();
    assert_eq!(restored.tabs[0].text, "I am typing");
    assert!(restored.tabs[0].dirty);
    assert_eq!(fs::read_to_string(&clean).unwrap(), "New data");
    println!("PASS async refresh: same-size clean edit, duplicate path, dirty conflict, deleted source, input while opening");
}

fn main() {
    let mut args = env::args_os().skip(1);
    let exe = fs::canonicalize(
        args.next()
            .expect("usage: storage-app.exe path-to-folio.exe [--seeded-only]"),
    )
    .unwrap();
    assert!(exe.is_file());
    seeded(&exe);
    if !args.any(|s| s == "--seeded-only") {
        from_args(&exe);
        long_selection_and_scroll(&exe);
        multiple_instances(&exe);
        find_and_replace(&exe);
        files_changed_on_disk(&exe);
    }
}
