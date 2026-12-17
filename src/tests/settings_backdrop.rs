//! Windows.Graphics.Capture of the test window, never a display or the user's Notepad.
use super::modal_scene::{pixel, scene};
use super::*;
use crate::ui::Hit;

fn tone(p: [u8; 4]) -> String {
    format!("#{:02X}{:02X}{:02X}", p[2], p[1], p[0])
}
fn distance(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}
unsafe fn style(h: H) -> i32 {
    let get = api!(
        dll("dwmapi.dll"),
        "DwmGetWindowAttribute",
        unsafe extern "system" fn(H, u32, *mut Rc, u32) -> i32
    );
    let mut r = Rc::default();
    assert!(get(h, 38, &mut r, 4) >= 0);
    r.l
}
unsafe fn owned_popup(owner: H) -> H {
    let class = wide(POPUP);
    let mut h = NIL;
    loop {
        h = FindWindowExW(NIL, h, class.as_ptr(), null());
        if h.is_null() {
            return h;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(h, &mut pid) != 0
            && pid == std::process::id()
            && GetWindow(h, 4) == owner
            && IsWindowVisible(h) != 0
        {
            return h;
        }
    }
}
unsafe fn take_view(
    h: H,
    dev: &Device,
    st: &Stream,
    settings: bool,
    dark: bool,
    phase: &str,
) -> ([u8; 4], [u8; 4]) {
    let (title, editor, card, tab) = APP.with(|p| {
        let p = p.borrow();
        let app = p.as_ref().unwrap();
        let l = &app.layout;
        (
            l.title,
            l.editor,
            l.rect(Hit::ThemeSetting),
            l.rect(Hit::Tab(app.active())),
        )
    });
    let frame = frame::bounds(h).unwrap();
    let mut org = Point::default();
    ClientToScreen(h, &mut org);
    let y = title.bottom + org.y - frame.t;
    let w = st.size.i as u32;
    let bx = org.x - frame.l + px(18, 120);
    let doc = editor.top + org.y - frame.t + 126;
    let pixels = scene(h, dev, st);
    let paper = pixel(&pixels, w, bx, if settings { y + 118 } else { doc });
    let layer = if settings {
        paper
    } else {
        assert!(tab.width() > px(100, 120));
        pixel(
            &pixels,
            w,
            org.x - frame.l + tab.right - px(53, 120),
            org.y - frame.t + tab.top + px(5, 120),
        )
    };
    let header = pixel(&pixels, w, bx, y - 4);
    let seam = pixel(&pixels, w, bx, y + 4);
    eprintln!(
        "theme={} {phase}: title={}, seam={}, paper={}, active layer={}, DWM={}",
        if dark { "dark" } else { "light" },
        tone(header),
        tone(seam),
        tone(paper),
        tone(layer),
        style(h)
    );
    assert_eq!(style(h), 4);
    assert_ne!(header, layer, "the active layer has no distinct tint");
    if settings {
        assert!(
            distance(layer, seam) <= 2,
            "Settings seam/body disagree: {} vs {}",
            tone(seam),
            tone(layer)
        );
        let x = org.x - frame.l + card.right - px(19, 120);
        let cy = org.y - frame.t + card.top + px(16, 120);
        let p = pixel(&pixels, w, x, cy);
        assert!(
            distance(p, paper) >= 4,
            "Settings card doesn't stand out from Mica"
        );
        eprintln!("  first card={}", tone(p));
    } else {
        assert_eq!(
            paper,
            if dark {
                [39, 39, 39, 255]
            } else {
                [249, 249, 249, 255]
            }
        );
    }
    if settings && phase == "active" {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("qa");
        bmp(
            &dir,
            if dark {
                "settings-active-layer-dark"
            } else {
                "settings-active-layer-light"
            },
            &[pixels],
            w,
        );
    }
    (header, layer)
}

fn same_colors(reference: ([u8; 4], [u8; 4]), actual: ([u8; 4], [u8; 4])) {
    assert!(
        distance(reference.0, actual.0) <= 2,
        "Settings changed the title: {} → {}",
        tone(reference.0),
        tone(actual.0),
    );
    assert!(
        distance(reference.1, actual.1) <= 2,
        "Settings body {} doesn't match the active tab {}",
        tone(actual.1),
        tone(reference.1),
    );
}

#[test]
#[ignore = "opt-in composited own Settings fixture, no display capture or wallpaper changes"]
fn settings_backdrop_compositor() {
    unsafe {
        let old = SetThreadDpiAwarenessContext(-4isize as H);
        let dev = Device::new();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("qa")
            .join(format!("settings-mica-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kind = "folio.Settings.Backdrop.Synthetic";
        assert!(init_class(kind, frame::proc, NIL, 0));
        assert!(init_class(POPUP, crate::popup::proc, NIL, 0x20000));
        let work = monitor(Point { x: 80, y: 80 });
        for dark in [true, false] {
            let root = dir.join(if dark { "dark" } else { "light" });
            std::fs::create_dir_all(&root).unwrap();
            let mut app = App::new(
                root.clone(),
                SessionStore::acquire(&root).unwrap(),
                Default::default(),
                Prefs::default(),
                true,
            );
            let l = work.l + 28;
            let t = work.t + 28;
            let h = create(
                0x0088,
                kind,
                "folio Settings Mica fixture",
                0x02cf0000,
                Rc {
                    l,
                    t,
                    r: (l + 1280).min(work.r - 40),
                    b: (t + 920).min(work.b - 40),
                },
                NIL,
                0,
            );
            assert!(!h.is_null());
            let peer = create(
                0x0080,
                "STATIC",
                "folio fixture peer",
                WS_POPUP,
                Rc {
                    l: work.r - 2,
                    t: work.b - 2,
                    r: work.r,
                    b: work.b,
                },
                NIL,
                0,
            );
            assert!(!peer.is_null());
            ShowWindow(peer, 4);
            app.h = h;
            app.dpi = GetDpiForWindow(h);
            assert_eq!(
                app.dpi, 120,
                "This comparison is at the installed reference scale"
            );
            app.prefs.theme = if dark { 2 } else { 1 };
            APP.with(|a| *a.borrow_mut() = Some(app));
            assert!(APP.with(|a| a.borrow_mut().as_mut().unwrap().start()));
            let edit = APP.with(|a| a.borrow().as_ref().unwrap().edit());
            let fixture = wide("Synthetic native editor unchanged");
            send(edit, EM_REPLACESEL, 1, fixture.as_ptr() as _);
            ShowWindow(h, 4);
            SetActiveWindow(h);
            assert_eq!(GetActiveWindow(), h);
            send(h, 0x86, 1, 0);
            UpdateWindow(h);
            let editor_margins = APP.with(|a| a.borrow().as_ref().unwrap().frame_margins);
            let st = dev.open_with_secondary(h);
            let tab_active = take_view(h, &dev, &st, false, dark, "editor active");
            SetActiveWindow(peer);
            assert_ne!(GetActiveWindow(), h);
            send(h, 0x86, 0, 0);
            let tab_idle = take_view(h, &dev, &st, false, dark, "editor inactive");
            SetActiveWindow(h);
            send(h, 0x86, 1, 0);
            send(h, WM_COMMAND, 40007, 0); // Actual settings switch.
            pump(225);
            assert_eq!(IsWindowVisible(edit), 0);
            assert_eq!(
                APP.with(|a| a.borrow().as_ref().unwrap().frame_margins),
                (-1, 0)
            );
            send(h, 0x86, 1, 0);
            UpdateWindow(h);
            let settings_active = take_view(h, &dev, &st, true, dark, "active");
            same_colors(tab_active, settings_active);
            SetActiveWindow(peer);
            assert_ne!(GetActiveWindow(), h);
            send(h, 0x86, 0, 0);
            pump(65);
            let settings_idle = take_view(h, &dev, &st, true, dark, "inactive");
            same_colors(tab_idle, settings_idle);
            let shift_tab = distance(tab_active.1, tab_idle.1);
            let shift_page = distance(settings_active.1, settings_idle.1);
            eprintln!(
                "  active-tab / Settings shift on compositor activation: {shift_tab}/{shift_page}"
            );
            assert!(shift_tab > 0 && shift_tab.abs_diff(shift_page) <= 2);
            SetActiveWindow(h);
            let theme = APP.with(|a| a.borrow().as_ref().unwrap().layout.rect(Hit::ThemeSetting));
            let point = packed(
                theme.left + theme.width() / 2,
                theme.top + theme.height() / 2,
            );
            send(h, WM_LBUTTONDOWN, 1, point);
            send(h, WM_LBUTTONUP, 0, point);
            let popup = owned_popup(h);
            assert!(!popup.is_null());
            let rb = frame::bounds(h).unwrap();
            let p = frame::bounds(popup).unwrap();
            let capture = scene(h, &dev, &st);
            let menu = pixel(&capture, st.size.i as u32, p.l - rb.l + 40, p.t - rb.t + 2);
            assert!(
                distance(
                    menu,
                    if dark {
                        [44, 44, 44, 255]
                    } else {
                        [249, 249, 249, 255]
                    }
                ) <= 2
            );
            eprintln!("  settings dropdown={}", tone(menu));
            assert!(crate::popup::key(27));
            assert!(owned_popup(h).is_null());
            // Apply the alternate theme from the real popup, not a forced
            // reset of the backdrop. Its command is delivered on WM_ACTION.
            send(h, WM_LBUTTONDOWN, 1, point);
            send(h, WM_LBUTTONUP, 0, point);
            assert!(!owned_popup(h).is_null());
            assert!(crate::popup::key(0x24));
            if !dark {
                assert!(crate::popup::key(40));
            }
            assert!(crate::popup::key(13));
            pump(160);
            assert!(APP.with(|a| a
                .borrow()
                .as_ref()
                .is_some_and(|a| a.settings && a.dark != dark)));
            send(h, 0x86, 1, 0);
            let changed = take_view(h, &dev, &st, true, !dark, "theme applied from menu");
            send(h, WM_COMMAND, 40007, 0);
            same_colors(
                take_view(h, &dev, &st, false, !dark, "editor after theme change"),
                changed,
            );
            send(h, WM_COMMAND, 40007, 0);
            send(h, WM_COMMAND, if dark { 40020 } else { 40019 }, 0);
            pump(120);
            send(h, WM_COMMAND, 40007, 0);
            assert_ne!(IsWindowVisible(edit), 0);
            assert_eq!(text(edit), "Synthetic native editor unchanged");
            assert_eq!(
                APP.with(|a| a.borrow().as_ref().unwrap().frame_margins),
                editor_margins
            );
            same_colors(
                tab_active,
                take_view(h, &dev, &st, false, dark, "editor restored"),
            );
            send(h, WM_COMMAND, 40007, 0);
            pump(225);
            same_colors(
                tab_active,
                take_view(h, &dev, &st, true, dark, "settings reopened"),
            );
            drop(st);
            DestroyWindow(h);
            DestroyWindow(peer);
            APP.with(|a| a.borrow_mut().take());
        }
        SetThreadDpiAwarenessContext(old);
    }
}
