use super::*;
use std::{
    fs,
    io::Write,
    ops::Deref,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Each test creates only synthetic data in a private, newly-created directory.
/// Cleanup is limited to files here, never a recursive delete of a supplied path.
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "folio-case-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Deref for Fixture {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Ok(entries) = fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_file()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn utf_files_roundtrip_every_eol_with_non_bmp_text() {
    let d = Fixture::new();
    let p = d.join("Блокнот 🌱.txt");
    for encoding in [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
    ] {
        for eol in [Eol::CrLf, Eol::Lf, Eol::Cr] {
            let text = "🌱\r\nЯ пишу Rust\r\n组合\r\n".to_owned();
            let mut tab = Tab {
                text: text.clone().into(),
                encoding,
                eol,
                dirty: true,
                ..Tab::default()
            };
            save(&mut tab, &p, true).unwrap();
            assert!(!tab.dirty);
            let mut loaded = open(&p).unwrap();
            assert_eq!(loaded.text, text);
            assert_eq!(loaded.encoding, encoding);
            assert_eq!(loaded.eol, eol);
            assert_eq!(loaded.stamp, tab.stamp);
            let data = fs::read(&p).unwrap();
            save(&mut loaded, &p, false).unwrap();
            assert_eq!(fs::read(&p).unwrap(), data);
        }
    }
    assert_eq!(
        fs::read_dir(&*d).unwrap().count(),
        1,
        "No orphan .bak / .tmp files"
    );
}

#[test]
fn malformed_input_never_silently_truncated_or_replaced() {
    let d = Fixture::new();
    let p = d.join("invalid.txt");
    for raw in [
        &b"\xff\xfe\x31"[..],
        b"\xfe\xff\xd8\x11",
        b"\xef\xbb\xbf\xff",
        b"ab\0cd",
        b"\xff\xfe\0\0",
    ] {
        fs::write(&p, raw).unwrap();
        assert_eq!(open(&p).unwrap_err().kind(), ErrorKind::InvalidData);
        assert_eq!(fs::read(&p).unwrap(), raw);
    }
    let mut tab = Tab {
        text: "left\0right".into(),
        dirty: true,
        ..Tab::default()
    };
    assert!(save(&mut tab, &p, true).is_err());
    assert!(tab.dirty);
}

#[test]
fn mixed_endings_survive_roundtrip_and_session() {
    let d = Fixture::new();
    let p = d.join("mixed.txt");
    let source = "a\nb\rc\r\nd\n";
    fs::write(&p, source).unwrap();
    let session = Session {
        tabs: vec![open(&p).unwrap()],
        active: 0,
    };
    let store = SessionStore::acquire(&d).unwrap();
    store.save(&session).unwrap();
    let mut tab = store.load().unwrap().tabs.remove(0);
    assert_eq!(tab.text, "a\r\nb\r\nc\r\nd\r\n");
    assert_eq!(tab.eol, Eol::Lf);
    save(&mut tab, &p, false).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), source);
    tab.eol = Eol::CrLf;
    save(&mut tab, &p, false).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), tab.text.as_str());
}

#[test]
fn unnamed_named_and_clean_tabs_reopen_without_writing_sources() {
    let d = Fixture::new();
    let p = d.join("иллюстрация-🐿.txt");
    let original = "Не изменять.\n";
    fs::write(&p, original).unwrap();
    let mut dirty = open(&p).unwrap();
    dirty.text = "Линия 1\r\nЛиния 2\r\n🍏".into();
    dirty.dirty = true;
    dirty.selection = (9, 15);
    dirty.first_line = 1;
    let unnamed = Tab {
        text: "🍏".repeat(40_000).into(),
        selection: (70_000, 80_000),
        dirty: true,
        encoding: Encoding::Utf16Be,
        eol: Eol::Cr,
        ..Tab::default()
    };
    let clean_path = d.join("existing.txt");
    fs::write(&clean_path, "hello").unwrap();
    let session = Session {
        tabs: vec![unnamed, dirty, open(&clean_path).unwrap(), Tab::default()],
        active: 1,
    };
    {
        let store = SessionStore::acquire(&d).unwrap();
        assert_eq!(store.load().unwrap(), Session::default());
        store.save(&session).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), original);
    }
    // Simulate the next launch: the original was edited elsewhere.
    fs::write(&p, "Новая версия").unwrap();
    fs::remove_file(&clean_path).unwrap();
    let store = SessionStore::acquire(&d).unwrap();
    let mut restored = store.load().unwrap();
    assert_eq!(restored, session);
    assert_eq!(
        save(&mut restored.tabs[1], &p, false).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(&p).unwrap(), "Новая версия");
    assert!(restored.tabs[1].dirty);
    assert!(!clean_path.exists());
    store.clear().unwrap();
    assert_eq!(store.load().unwrap(), Session::default());
}

#[test]
fn same_size_on_disk_edit_and_deleted_destination_require_confirmation() {
    let d = Fixture::new();
    let p = d.join("out.txt");
    fs::write(&p, "AAA").unwrap();
    let mut tab = open(&p).unwrap();
    tab.text = "editor".into();
    tab.dirty = true;
    let before = tab.clone();
    fs::write(&p, "BBB").unwrap();
    assert_eq!(
        save(&mut tab, &p, false).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(tab, before);
    assert_eq!(fs::read(&p).unwrap(), b"BBB");
    save(&mut tab, &p, true).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"editor");
    fs::remove_file(&p).unwrap();
    assert_eq!(
        save(&mut tab, &p, false).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert!(!p.exists());
    save(&mut tab, &p, true).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"editor");
}

#[test]
fn new_tab_cannot_overwrite_an_unrelated_file_unannounced() {
    let d = Fixture::new();
    let p = d.join("not-mine.txt");
    fs::write(&p, "old").unwrap();
    let mut tab = Tab {
        text: "new".into(),
        dirty: true,
        ..Tab::default()
    };
    assert_eq!(
        save(&mut tab, &p, false).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&p).unwrap(), b"old");
    assert!(tab.path.is_none() && tab.dirty);
    assert_eq!(fs::read_dir(&*d).unwrap().count(), 1);
    save(&mut tab, &p, true).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"new");
}

#[test]
fn session_lock_persists_until_drop_and_survives_stale_lockfile() {
    let d = Fixture::new();
    let first = SessionStore::acquire(&d).unwrap();
    assert_eq!(
        SessionStore::acquire(&d).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    drop(first);
    let second = SessionStore::acquire(&d).unwrap();
    assert!(second.load().unwrap().tabs.is_empty());
}

#[test]
fn corruption_does_not_silently_destroy_an_old_session() {
    let d = Fixture::new();
    let store = SessionStore::acquire(&d).unwrap();
    let p = d.join("session-v1.bin");
    let previous = Session {
        tabs: vec![Tab {
            text: "abc".into(),
            dirty: true,
            ..Tab::default()
        }],
        active: 0,
    };
    store.save(&previous).unwrap();
    let mut bytes = fs::read(&p).unwrap();
    bytes[18] ^= 1;
    fs::write(&p, &bytes).unwrap();
    assert_eq!(store.load().unwrap_err().kind(), ErrorKind::InvalidData);
    assert!(store.save(&Session::default()).is_err());
    assert_eq!(fs::read(&p).unwrap(), bytes);
    store.clear().unwrap();
    store.save(&previous).unwrap();
    assert_eq!(store.load().unwrap(), previous);
}

#[test]
fn failed_or_interrupted_snapshot_keeps_last_complete_state() {
    let d = Fixture::new();
    let store = SessionStore::acquire(&d).unwrap();
    let mut s = Session {
        tabs: vec![Tab {
            text: "old".into(),
            dirty: true,
            ..Tab::default()
        }],
        active: 0,
    };
    store.save(&s).unwrap();
    let mut bad = s.clone();
    bad.active = 5;
    assert!(store.save(&bad).is_err());
    let mut partial = File::create(d.join(".folio-aborted.tmp")).unwrap();
    partial.write_all(b"truncated state").unwrap();
    assert_eq!(store.load().unwrap(), s);
    s.tabs[0].text = "new".into();
    store.save(&s).unwrap();
    assert_eq!(store.load().unwrap(), s);
}

#[test]
fn empty_and_bom_only_documents_are_valid() {
    let d = Fixture::new();
    let p = d.join("empty.txt");
    for raw in [&b""[..], b"\xef\xbb\xbf", b"\xff\xfe", b"\xfe\xff"] {
        fs::write(&p, raw).unwrap();
        let mut tab = open(&p).unwrap();
        assert!(tab.text.is_empty());
        save(&mut tab, &p, false).unwrap();
        assert_eq!(fs::read(&p).unwrap(), raw);
    }
}

#[cfg(windows)]
#[test]
fn ansi_never_silently_substitutes_question_marks() {
    let d = Fixture::new();
    let p = d.join("ansi.txt");
    let mut tab = Tab {
        encoding: Encoding::Ansi,
        text: "plain".into(),
        ..Tab::default()
    };
    save(&mut tab, &p, false).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"plain");
    tab.text = "🙂漢字".into();
    tab.dirty = true;
    match save(&mut tab, &p, false) {
        Err(e) => {
            assert_eq!(e.kind(), ErrorKind::InvalidData);
            assert_eq!(fs::read(&p).unwrap(), b"plain");
            assert!(tab.dirty);
        }
        Ok(()) => assert_eq!(open(&p).unwrap().text, tab.text),
    }
}

#[cfg(windows)]
#[test]
fn blocked_replace_preserves_source_and_dirty_state() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Fixture::new();
    let p = d.join("held.txt");
    fs::write(&p, "start").unwrap();
    let mut tab = open(&p).unwrap();
    tab.text = "pending".into();
    tab.dirty = true;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&p)
        .unwrap();
    assert!(save(&mut tab, &p, false).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"start");
    assert!(tab.dirty);
    drop(held);
    save(&mut tab, &p, false).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"pending");
}

#[test]
fn crc_slicing_matches_bitwise_xz_across_lengths_and_split_points() {
    let mut data = [0u8; 1024];
    let mut seed = 0x2b7c_d311u32;
    for b in &mut data {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        *b = seed as u8;
    }
    let mut reference = !0u64;
    for n in 0..=data.len() {
        assert_eq!(checksum(0, &data[..n]), !reference, "size {n}");
        for split in [0, n / 2, n.saturating_sub(3), n] {
            assert_eq!(
                checksum(checksum(0, &data[..split]), &data[split..n]),
                !reference,
                "size {n}, split {split}"
            );
        }
        if let Some(&b) = data.get(n) {
            reference ^= b as u64;
            for _ in 0..8 {
                reference = (reference >> 1)
                    ^ if reference & 1 != 0 {
                        0xc96c5795d7870f42
                    } else {
                        0
                    };
            }
        }
    }
}

#[test]
fn incremental_crc_matches_standard_vector() {
    assert_eq!(checksum(checksum(0, b"1234"), b"56789"), 0x995dc9bbdf1939fa);
}

#[test]
fn refresh_clean_draft_missing_invalid_and_unchanged() {
    use std::time::Duration;
    assert!(refresh_async(&[]).is_none());
    assert!(refresh_async(&[Tab::default()]).is_none());
    let d = Fixture::new();
    let mut tabs = Vec::new();
    for i in 0..6 {
        let p = d.join(format!("{i}.txt"));
        fs::write(&p, "old").unwrap();
        let mut tab = open(&p).unwrap();
        match i {
            0 => (),
            1 => fs::write(&p, "new").unwrap(), // same length, checksum differs
            2 => {
                tab.text = "Draft".into();
                tab.dirty = true;
                fs::write(&p, "xyz").unwrap();
            }
            3 => fs::remove_file(&p).unwrap(),
            4 => fs::write(&p, b"\xff\xfe\x00").unwrap(), // undecodable
            5 => {
                tab.text = "Draft".into();
                tab.dirty = true;
                fs::write(&p, b"\xff\xfe\x00\x00").unwrap();
            }
            _ => unreachable!(),
        }
        tabs.push(tab);
    }
    let rx = refresh_async(&tabs).unwrap();
    let changed = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(changed.matches(&tabs[1]));
    assert!(!changed.matches(&tabs[0]));
    let DiskState::Changed(ref current) = changed.state else {
        panic!("Expected changed document")
    };
    assert_eq!(current.text, "new");
    assert!(!current.dirty);
    assert!(
        !changed.matches(current),
        "A stale result should not match a newer stamp"
    );
    for i in 2..6 {
        let update = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(update.matches(&tabs[i]));
        assert!(matches!(
            (i, update.state),
            (2, DiskState::Conflict)
                | (3, DiskState::Missing)
                | (4, DiskState::Unavailable)
                | (5, DiskState::Conflict)
        ));
    }
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    ));
    assert_eq!(tabs[2].text, "Draft");
    assert_eq!(tabs[5].text, "Draft");
    assert_eq!(
        tabs[1].text, "old",
        "The UI decides whether to apply the result"
    );
}

#[cfg(windows)]
#[test]
fn refresh_skips_an_actual_directory_link_when_permitted() {
    use std::os::windows::fs::symlink_dir;
    let d = Fixture::new();
    let p = d.join("target.txt");
    fs::write(&p, "a").unwrap();
    let mut tab = open(&p).unwrap();
    fs::write(&p, "b").unwrap();
    let second = Fixture::new();
    let link = second.join("link");
    match symlink_dir(&*d, &link) {
        Ok(()) => (),
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!(
                "OS disallows creating symbolic links; pure reparse-attribute tests still ran."
            );
            return;
        }
        Err(e) => panic!("Cannot make synthetic test link: {e}"),
    }
    tab.path = Some(link.join("target.txt"));
    let rx = refresh_async(&[tab]).unwrap();
    let response = rx.recv_timeout(std::time::Duration::from_secs(5));
    fs::remove_dir(&link).unwrap();
    assert!(matches!(
        response,
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    ));
    assert_eq!(fs::read_to_string(p).unwrap(), "b");
}

#[test]
fn markdown_mode_roundtrips_without_growing_v1_or_affecting_dirty() {
    let d = Fixture::new();
    let p = d.join("doc.md");
    let state = d.join("session-v1.bin");
    fs::write(&p, "# 🍏\n*Пример*\n").unwrap();
    let base = open(&p).unwrap();
    assert_eq!(base.markdown, 0);
    assert_eq!(Tab::default().markdown, 0);
    let mut tab = base.clone();
    let mut size = None;
    for markdown in 0..=2 {
        for dirty in [false, true] {
            tab.markdown = markdown;
            tab.dirty = dirty;
            let snapshot = Session {
                tabs: vec![tab.clone()],
                active: 0,
            };
            {
                let store = SessionStore::acquire(&d).unwrap();
                store.load().unwrap();
                store.save(&snapshot).unwrap();
            }
            let raw = fs::read(&state).unwrap();
            assert_eq!(
                raw[18],
                (markdown << 1) | dirty as u8,
                "Original v1 flag byte"
            );
            assert_eq!(*size.get_or_insert(raw.len()), raw.len());
            let store = SessionStore::acquire(&d).unwrap();
            assert_eq!(store.load().unwrap(), snapshot);
        }
    }
    let raw = fs::read(&state).unwrap();
    let store = SessionStore::acquire(&d).unwrap();
    store.load().unwrap();
    tab.markdown = 3;
    assert!(store
        .save(&Session {
            tabs: vec![tab],
            active: 0
        })
        .is_err());
    assert_eq!(fs::read(&state).unwrap(), raw);
    let mut bad = raw;
    bad[18] = 7;
    let end = bad.len() - 8;
    let sum = checksum(0, &bad[..end]);
    bad[end..].copy_from_slice(&sum.to_le_bytes());
    fs::write(&state, bad).unwrap();
    assert!(store.load().is_err());
    assert!(store.save(&Session::default()).is_err());
}
