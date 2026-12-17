//! Exercise the production menu and its queue, not the 40021 automation shortcut.
use super::{Cmd, CURRENT};
#[path = "format_toolbar.rs"]
mod toolbar;
use crate::{
    app::{App, APP},
    events, rich,
    settings::Prefs,
    storage::SessionStore,
    ui::Hit,
    win::*,
};
use std::{
    fs,
    mem::zeroed,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[link(name = "user32")]
extern "system" {
    fn PeekMessageW(m: *mut Msg, h: H, first: u32, last: u32, remove: u32) -> i32;
}
unsafe fn toggle(h: H, previous: bool) {
    let view = APP.with(|p| p.borrow().as_ref().unwrap().layout.rect(Hit::View));
    assert!(view.width() > 0);
    let pos =
        (view.left + view.width() / 2) as isize | (((view.top + view.height() / 2) as isize) << 16);
    send(h, WM_LBUTTONDOWN, 1, pos);
    send(h, WM_LBUTTONUP, 0, pos);
    CURRENT.with(|p| {
        let b = p.borrow();
        let popup = b.as_ref().expect("View menu should open");
        let item = popup
            .rows
            .iter()
            .find(|r| r.cmd == Cmd::Markdown)
            .expect("Markdown item");
        assert_eq!(item.label, "Markdown");
        assert_eq!(item.key, "Ctrl+Shift+M");
        assert!(item.enabled);
        assert_eq!(item.check, previous);
        eprintln!(
            "View -> Markdown checked={} shortcut={}",
            item.check, item.key
        );
    });
    assert!(super::key(0x23)); // End selects the last enabled item.
    assert!(super::key(13)); // Enter executes it.
    let mut m: Msg = zeroed();
    assert_ne!(PeekMessageW(&mut m, h, WM_ACTION, WM_ACTION, 1), 0);
    DispatchMessageW(&m);
    let edit = APP.with(|p| p.borrow().as_ref().unwrap().edit());
    assert_eq!(rich::is_rich(edit), !previous);
    assert!(APP.with(|p| p.borrow().as_ref().unwrap().layout.rect(Hit::Bold).width() > 0));
}
#[test]
fn plain_md_and_checked_view_menu() {
    unsafe {
        let profile = std::env::temp_dir().join(format!(
            "folio-view-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&profile).unwrap();
        let path = profile.join("source.md");
        let body = "# Заголовок\r\n**one** 🌿";
        fs::write(&path, body).unwrap();
        let store = SessionStore::acquire(&profile).unwrap();
        let mut a = App::new(profile, store, Default::default(), Prefs::default(), true);
        let class = "folio.View.Synthetic";
        assert!(init_class(class, events::proc, NIL, 8));
        assert!(init_class(POPUP, super::proc, NIL, 0x20000));
        let h = create(
            0x08000080,
            class,
            "View synthetic",
            0x02cf0000,
            Rc {
                l: 0,
                t: 0,
                r: 1600,
                b: 720,
            },
            NIL,
            0,
        );
        assert!(!h.is_null());
        a.h = h;
        a.dpi = GetDpiForWindow(h);
        APP.with(|p| *p.borrow_mut() = Some(a));
        SetWindowPos(h, NIL, 0, 0, 0, 0, 0x37);
        APP.with(|p| {
            let mut state = p.borrow_mut();
            let app = state.as_mut().unwrap();
            assert!(app.start());
            assert!(app.enqueue_open(vec![path.clone()]));
        });
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let mut m: Msg = zeroed();
            while PeekMessageW(&mut m, h, WM_OPEN_READY, WM_OPEN_READY, 1) != 0 {
                DispatchMessageW(&m);
            }
            let ready = APP.with(|p| {
                let b = p.borrow();
                let a = b.as_ref().unwrap();
                a.docs.tabs[a.active()].path.as_ref() == Some(&path)
            });
            if ready {
                break;
            }
            assert!(Instant::now() < until, "Synthetic Markdown open timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
        let edit = APP.with(|p| p.borrow().as_ref().unwrap().edit());
        assert!(!rich::is_rich(edit));
        assert!(APP.with(|p| p.borrow().as_ref().unwrap().layout.rect(Hit::Bold).width() > 0));
        super::menu_motion_test::menus(h);
        send(edit, EM_SETSEL, 0, 0);
        send(edit, 0x102, 'Ы' as usize, 1);
        toggle(h, false);
        let rich_edit = APP.with(|p| p.borrow().as_ref().unwrap().edit());
        assert_eq!(rich::read(rich_edit), Some(format!("Ы{body}")));
        send(rich_edit, EM_SETSEL, 0, 0);
        send(rich_edit, 0x102, 'z' as usize, 1);
        toggle(h, true);
        let expected = format!("zЫ{body}");
        APP.with(|p| {
            let mut state = p.borrow_mut();
            let app = state.as_mut().unwrap();
            assert!(app.snapshot(0));
            assert_eq!(app.docs.tabs[0].text, expected);
            assert_eq!(app.docs.tabs[0].markdown, 1);
        });
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
        // A pre-existing format=0 profile must still be able to opt in from the toolbar.
        APP.with(|p| {
            let mut state = p.borrow_mut();
            let app = state.as_mut().unwrap();
            app.prefs.formatting = false;
            app.reflow();
        });
        toolbar::native(h, &expected);
        assert!(APP.with(|p| p.borrow().as_ref().unwrap().prefs.formatting));
        // Navigation must reveal the complete focused setting on a small window.
        SetWindowPos(h, NIL, 0, 0, 492, 326, 0x16);
        send(h, WM_COMMAND, 40007, 0);
        APP.with(|p| {
            let mut state = p.borrow_mut();
            let a = state.as_mut().unwrap();
            for expected in [
                Hit::Back,
                Hit::ThemeSetting,
                Hit::FontSetting,
                Hit::WrapSetting,
                Hit::FormatSetting,
                Hit::OpenSetting,
                Hit::SessionSetting,
                Hit::RecentSetting,
                Hit::SpellSetting,
                Hit::About,
            ] {
                a.step_setting(false);
                assert_eq!(a.keyboard, expected);
                let rect = a.layout.rect(expected);
                assert!(
                    rect.height() > 0 && rect.bottom <= a.layout.height,
                    "missing {expected:?}"
                );
            }
            a.step_setting(true);
            assert_eq!(a.keyboard, Hit::SpellSetting);
            let prior = a.prefs.spelling;
            let mut key: Msg = zeroed();
            key.id = WM_KEYDOWN;
            key.w = 32;
            key.hwnd = h;
            if !down(0x11) && !down(0x12) {
                assert!(a.key(&key));
                assert_ne!(a.prefs.spelling, prior);
                a.click(Hit::SpellSetting);
            }
        });
        send(h, WM_COMMAND, 40007, 0);
        send(h, WM_CLOSE, 0, 0);
        APP.with(|p| p.borrow_mut().take());
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }
}
