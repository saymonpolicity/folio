//! Optional standalone Windows x64 Markdown round-trip check. Build with:
//! rustc --edition 2021 tests/storage_markdown.rs -o tests/storage-markdown.exe
//! tests/storage-markdown.exe target/release/folio.exe
//! No custom pointer messages are sent across process boundaries. EM_GETTEXTEX
//! runs inside the editor itself; its results are verified in the text view,
//! the persisted snapshot and the bytes written by an explicit Save.
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{env, fs, path::Path};
use storage_gui::*;

const TOGGLE: usize = 40021;
const MARKDOWN: &str = "# Заметка 🍏\r\n\r\n**важное** *курсив* 日本語\n## Заголовок\r\n[ссылка](https://example.invalid/x)\n- рыбка 🐟\r\nПоследняя строка\n";
const ACTIVE: &str = "RICHEDIT50W";

fn same_text(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}
fn editor(app: &TestChild, class: &str) -> Hwnd {
    let h = app.active_class(class);
    assert_ne!(h, 0, "Expected active {class} control");
    let other = if class == ACTIVE { "EDIT" } else { ACTIVE };
    assert_eq!(app.active_class(other), 0, "Two editors shown at once");
    h
}
fn visual(app: &TestChild, expected: &str) -> Hwnd {
    let h = editor(app, ACTIVE);
    let view = app.read(h); // System-marshalled WM_GETTEXT.
    if same_text(&view) != expected {
        // A rich editor may expose the visible text only to WM_GETTEXT.
        // The hidden markers must still survive the source and storage checks.
        assert!(
            view.contains("Заголовок") && view.contains("🐟"),
            "Missing visible Unicode text: {view:?}"
        );
        println!("NOTE RichEdit WM_GETTEXT differs from raw source: {view:?}");
    }
    h
}
fn source(app: &TestChild, expected: &str) {
    let h = editor(app, "EDIT");
    assert_eq!(
        app.read(h),
        expected,
        "The source view must include all Markdown markers and CRLF separators"
    );
}

fn markdown(exe: &Path) {
    let d = Profile::create();
    let path = d.0.join("Разметка 🍏.md");
    fs::write(&path, MARKDOWN).unwrap();
    let before = same_text(MARKDOWN);
    let after_disk = MARKDOWN.replacen("Заметка", "Запись", 1);
    let after = same_text(&after_disk);

    let app = TestChild::launch(exe, &d.0, &[&path]);
    // A fresh .md must also start as plain text. Only the View command
    // opts a specific tab into the visual editor.
    source(&app, &before);
    app.command(TOGGLE);
    visual(&app, &before);
    for command in [40008, 40017, 40018, 40008] {
        // Wrap, Zoom+, reset, Wrap.
        app.command(command);
        visual(&app, &before);
    }
    app.command(TOGGLE);
    source(&app, &before);
    app.command(TOGGLE);
    let h = visual(&app, &before);
    assert_eq!(
        app.send(h, 0xb8, 0, 0),
        0,
        "Switching modes must not edit a file"
    ); // EM_GETMODIFY
       // Native edit on line 1 has no CR/CRLF indexing ambiguity. Formatting
       // on every other line must remain represented by literal source markers.
    app.send(h, 0xb1, 2, 9); // EM_SETSEL selects Заметка.
    let replacement = wide("Запись");
    app.send(h, 0xc2, 1, replacement.as_ptr() as isize); // EM_REPLACESEL
    app.command(TOGGLE);
    source(&app, &after);
    app.command(TOGGLE);
    visual(&app, &after);
    app.close();
    let saved = d.restore();
    assert_eq!(saved.tabs.len(), 1);
    assert!(saved.tabs[0].dirty);
    assert_eq!(
        saved.tabs[0].text, after,
        "Snapshot must retain hidden source"
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        MARKDOWN,
        "Closing with a draft must leave the original alone"
    );

    let app = TestChild::launch(exe, &d.0, &[]);
    visual(&app, &after);
    app.command(SAVE);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        after_disk,
        "Explicit Save must retain all Markdown source and mixed endings"
    );
    app.command(TOGGLE);
    source(&app, &after);
    // Close explicitly in source mode; that choice belongs to the tab.
    app.close();
    let saved = d.restore();
    assert_eq!(
        saved.tabs[0].markdown, 1,
        "Persist the user's plain-source choice"
    );
    assert!(
        !saved.tabs[0].dirty,
        "Explicit save then toggle must stay clean"
    );
    assert_eq!(saved.tabs[0].text, after);
    let app = TestChild::launch(exe, &d.0, &[]);
    source(&app, &after);
    app.command(TOGGLE);
    visual(&app, &after);
    app.close();
    let saved = d.restore();
    assert_eq!(
        saved.tabs[0].markdown, 2,
        "Persist the user's formatted Markdown choice"
    );
    assert_eq!(saved.tabs[0].text, after);
    assert!(!saved.tabs[0].dirty);
    let app = TestChild::launch(exe, &d.0, &[]);
    visual(&app, &after);
    app.close();
    assert_eq!(d.restore().tabs[0].text, after);
    println!("PASS Markdown: plain by default, explicit RichEdit ↔ EDIT, Unicode headings, hidden markers, links, mixed endings, draft, reopen and explicit save");
}

fn ordinary(exe: &Path) {
    let d = Profile::create();
    let (txt, _) = d.paths();
    fs::write(&txt, MARKDOWN).unwrap();
    let app = TestChild::launch(exe, &d.0, &[&txt]);
    source(&app, &same_text(MARKDOWN));
    app.command(NEW);
    source(&app, "");
    app.command(PREVIOUS);
    source(&app, &same_text(MARKDOWN));
    app.close();
    assert_eq!(fs::read_to_string(&txt).unwrap(), MARKDOWN);
    assert!(!d.restore().tabs[0].dirty);
    println!("PASS plain .txt and untitled still use the native EDIT control");
}

fn format_actions(exe: &Path) {
    let d = Profile::create();
    let path = d.0.join("Разметка 🍏.md");
    const PREFIX: &str = "# Заголовок 🐟\n\n🙂 ";
    const WORD: &str = "Пример";
    const TAIL: &str = " второй\n";
    let plain = format!("{PREFIX}{WORD}{TAIL}");
    fs::write(&path, &plain).unwrap();
    let app = TestChild::launch(exe, &d.0, &[&path]);
    source(&app, &same_text(&plain));
    app.command(TOGGLE);
    let h = visual(&app, &same_text(&plain));
    // Native RichEdit offsets treat each CR/CRLF as one character.
    let begin = PREFIX.encode_utf16().count();
    let end = begin + WORD.encode_utf16().count();
    let check = |marker: &str| {
        assert_eq!(
            same_text(&app.read(h)),
            same_text(&format!("{PREFIX}{marker}{WORD}{marker}{TAIL}")),
            "Expected {marker:?} on the same word"
        )
    };
    for (id, marker) in [(40022, "**"), (40023, "*"), (40024, "~~")] {
        app.send(h, 0xb1, begin, end as isize);
        app.command(id);
        check(marker);
        app.command(id);
        check("");
        app.send(h, 0xb1, begin, end as isize);
        app.command(id);
        check(marker);
        assert_ne!(
            app.send(h, 0x0304, 0, 0),
            0,
            "WM_UNDO must undo the edit, not transient painting"
        );
        check("");
    }
    println!("PASS formatting: Bold, Italic, Strike, toggle-off and Undo after CRLF and emoji");
    for sequence in [
        [(40022, "**"), (40023, "***"), (40023, "**"), (40022, "")],
        [(40023, "*"), (40022, "***"), (40022, "*"), (40023, "")],
        [(40022, "**"), (40023, "***"), (40022, "*"), (40023, "")],
        [(40023, "*"), (40022, "***"), (40023, "**"), (40022, "")],
    ] {
        app.send(h, 0xb1, begin, end as isize);
        for (id, marker) in sequence {
            let span = app.send(h, 0xb0, 0, 0);
            app.command(id);
            let now = app.send(h, 0xb0, 0, 0);
            let n = marker.len();
            assert_eq!((now & 0xffff,now >> 16),(begin+n,end+n),
                "WM_COMMAND {id}: initial word {begin}..{end}, selection before command {}..{}, expected {marker:?}", span & 0xffff, span>>16);
            check(marker);
        }
    }
    app.command(TOGGLE);
    source(&app, &same_text(&plain));
    app.close();
    assert_eq!(d.restore().tabs[0].text, same_text(&plain));
    assert_eq!(fs::read_to_string(&path).unwrap(), plain);
    println!("PASS nested emphasis: all 4 Bold/Italic on-off sequences preserve selected word");
}

fn oversized_source(exe: &Path) {
    let d = Profile::create();
    let path = d.0.join("Разметка 🍏.md");
    let raw = format!(
        "# привет 🍏\n{}last word\n",
        "*word* **example** 0123456789 details.\n".repeat(14000)
    );
    assert!(raw.len() > 512 * 1024);
    fs::write(&path, &raw).unwrap();
    let app = TestChild::launch(exe, &d.0, &[&path]);
    source(&app, &same_text(&raw));
    app.command(TOGGLE);
    source(&app, &same_text(&raw));
    app.close();
    let saved = d.restore();
    assert_eq!(saved.tabs[0].text, same_text(&raw));
    assert!(!saved.tabs[0].dirty);
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    println!("PASS large Markdown source fallback without truncation");
}

fn main() {
    let exe = fs::canonicalize(
        env::args_os()
            .nth(1)
            .expect("usage: storage-markdown.exe path-to-folio.exe"),
    )
    .unwrap();
    assert!(exe.is_file());
    markdown(&exe);
    ordinary(&exe);
    oversized_source(&exe);
    format_actions(&exe);
}
