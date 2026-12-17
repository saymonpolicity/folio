//! Verify UI language through the actual app entry point, without changing Windows.
//! rustc --edition 2021 tests/language_app.rs -o qa/language-app.exe
//! qa/language-app.exe <portable-folio.exe> <folio-test-feature-build.exe>
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{
    env, fs,
    path::Path,
    ptr::null,
    thread::sleep,
    time::{Duration, Instant},
};
use storage_gui::*;

#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(h: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
    fn GetWindow(h: Hwnd, op: u32) -> Hwnd;
    fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
    fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32;
    fn IsWindow(h: Hwnd) -> i32;
    fn PostMessageW(h: Hwnd, message: u32, w: usize, l: isize) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

fn pid(h: Hwnd) -> u32 {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(h, &mut p);
    }
    p
}
fn owned(app: &TestChild, class: &str) -> Option<Hwnd> {
    let own = pid(app.main);
    assert_ne!(own, 0);
    let class = wide(class);
    let mut h = 0;
    loop {
        h = unsafe { FindWindowExW(0, h, class.as_ptr(), null()) };
        if h == 0 {
            return None;
        }
        if pid(h) == own && unsafe { GetWindow(h, 4) } == app.main {
            return Some(h);
        }
    }
}
fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(got) = ready() {
            return got;
        }
        assert!(Instant::now() < until, "test UI timed out");
        sleep(Duration::from_millis(15));
    }
}
fn probe(exe: &Path, ru: bool, note: &str) {
    let temp = Profile::create();
    let app = TestChild::launch(exe, &temp.0, &[]);
    let tr = |r, e| if ru { r } else { e };
    let absent = tr("Без имени", "Untitled");
    assert!(app.read(app.main).contains(absent));
    app.command(40007);
    assert!(app.read(app.main).contains(tr("Параметры", "Settings")));
    app.command(40007);
    assert!(app.read(app.main).contains(absent));

    for (command, title) in [
        (40011, tr("Файл", "File")),
        (40012, tr("Изменить", "Edit")),
        (40013, tr("Просмотр", "View")),
    ] {
        app.command(command);
        let h = wait(|| owned(&app, "folio.Popup.v1"));
        assert_eq!(app.read(h), title);
    }
    if let Some(h) = owned(&app, "folio.Popup.v1") {
        app.send(h, 0x10, 0, 0);
    }
    app.command(40005);
    let panel = app.child(app.main, "folio.Panel.v1", 102);
    assert_eq!(app.read(panel), tr("Найти", "Find"));
    app.command(40006);
    assert_eq!(app.read(panel), tr("Найти и заменить", "Find and replace"));
    app.command(40016);
    let original = "Synthetic Русский and English 😀";
    app.replace("", original);

    // Move only this synthetic window out of the monitor before the native modal.
    assert_ne!(
        unsafe { SetWindowPos(app.main, 0, -30000, -30000, 0, 0, 0x255) },
        0
    );
    assert_ne!(unsafe { PostMessageW(app.main, 0x111, 40010, 0) }, 0);
    let save = wait(|| owned(&app, "#32770"));
    let body = app.read(app.child(save, "STATIC", 3002));
    assert!(body.starts_with(tr(
        "Вы хотите сохранить изменения",
        "Do you want to save changes"
    )));
    assert!(body.contains(original));
    for (id, label) in [
        (1, tr("Сохранить", "Save")),
        (7, tr("Не сохранять", "Don't save")),
        (2, tr("Отмена", "Cancel")),
    ] {
        assert_eq!(app.read(app.child(save, "BUTTON", id)), label);
    }
    app.send(app.child(save, "BUTTON", 2), 0xf5, 0, 0);
    wait(|| (unsafe { IsWindow(save) } == 0).then_some(()));
    app.expect(original);
    app.close();
    assert_eq!(temp.restore().tabs[0].text, original);

    // Reopening when using the same isolated language must leave the data intact.
    let run = TestChild::launch(exe, &temp.0, &[]);
    run.expect(original);
    assert!(run.read(run.main).contains(original));
    run.close();
    let prefs = fs::read_to_string(temp.0.join("settings.ini")).unwrap();
    assert!(!prefs
        .lines()
        .any(|l| l.starts_with("lang") || l.starts_with("locale")));
    println!(
        "{note}: {} menu, search panel, Settings, save dialog and draft retained",
        if ru { "RU" } else { "EN" }
    );
}
fn main() {
    let mut args = env::args_os().skip(1);
    let actual = fs::canonicalize(args.next().expect("portable folio.exe")).unwrap();
    let feature = fs::canonicalize(args.next().expect("UI language QA executable")).unwrap();
    assert_ne!(actual, feature, "two different builds are required");
    let ru = unsafe { GetUserDefaultUILanguage() } & 0x03ff == 0x19;
    // Production must follow Windows even if a QA variable is inherited.
    env::set_var("FOLIO_QA_UI_LANGUAGE", if ru { "en-US" } else { "ru-RU" });
    probe(&actual, ru, "stock Windows display language");
    for (locale, russian) in [
        ("ru-RU", true),
        ("en-US", false),
        ("en-GB", false),
        ("de-DE", false),
    ] {
        env::set_var("FOLIO_QA_UI_LANGUAGE", locale);
        probe(&feature, russian, locale);
    }
    env::remove_var("FOLIO_QA_UI_LANGUAGE");
}
