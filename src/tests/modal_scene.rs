//! Real WGC composition with the synthetic owner's dim and modal windows.
use super::*;

thread_local! {
    static PROBE: std::cell::RefCell<Option<Probe>> = const { std::cell::RefCell::new(None) };
}

struct Probe {
    device: *const Device,
    stream: *const Stream,
    edit: H,
    peer: H,
    dark: bool,
    plain: bool,
    max: bool,
    ready: Instant,
    output: Option<std::thread::Result<()>>,
    closing: Option<Instant>,
}

#[link(name = "user32")]
extern "system" {
    fn IsWindowEnabled(h: H) -> i32;
    fn GetClassNameW(h: H, out: *mut u16, cap: i32) -> i32;
}
fn midpoint(r: Rc) -> Point {
    Point {
        x: r.l + r.w() / 2,
        y: r.t + r.h() / 2,
    }
}

unsafe fn assert_scene_isolated(owner: H) {
    let rect = frame::bounds(owner).unwrap();
    let mut h = owner;
    loop {
        h = GetWindow(h, 3); // GW_HWNDPREV, higher in the z order
        if h.is_null() {
            break;
        }
        if IsWindowVisible(h) == 0 {
            continue;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(h, &mut pid) == 0 || pid == std::process::id() {
            continue;
        }
        let style = GetWindowLongPtrW(h, -16) as u32;
        let ex = GetWindowLongPtrW(h, -20) as u32;
        if style & WS_POPUP == 0 && ex & 0x80 == 0 {
            continue;
        }
        let f = api!(
            dll("dwmapi.dll"),
            "DwmGetWindowAttribute",
            unsafe extern "system" fn(H, u32, *mut Rc, u32) -> i32
        );
        let mut state = Rc::default();
        if f(h, 14, &mut state, 4) >= 0 && state.l != 0 {
            continue;
        } // Cloaked shell windows are not drawn.
        let r = frame::bounds(h).unwrap_or_else(|| window(h));
        assert!(
            r.r <= rect.l || r.l >= rect.r || r.b <= rect.t || r.t >= rect.b,
            "Another application's popup intersects the synthetic capture: own={rect:?} other={r:?}"
        );
    }
}

pub(super) fn pixel(px: &[u8], w: u32, x: i32, y: i32) -> [u8; 4] {
    assert!(x >= 0 && x < w as i32 && y >= 0);
    let i = (y as usize * w as usize + x as usize) * 4;
    px[i..i + 4].try_into().unwrap()
}
pub(super) unsafe fn scene(owner: H, dev: &Device, st: &Stream) -> Vec<u8> {
    assert_scene_isolated(owner);
    let px = st.read(dev, st.size.i as u32, st.size.j as u32);
    assert_scene_isolated(owner);
    px
}
unsafe fn transition(
    owner: H,
    dev: &Device,
    st: &Stream,
    p: Point,
    dark: bool,
    open: bool,
    from: Instant,
) -> Vec<u8> {
    let expected = luminance(dark);
    let target = if open {
        toward_black(expected)
    } else {
        expected
    };
    let done = Instant::now() + Duration::from_millis(115);
    let mut n = 0;
    let mut first = None;
    let mut colors = Vec::new();
    let mut stable = None;
    while Instant::now() < done {
        assert_scene_isolated(owner);
        if let Some((px, image)) = st.next_pixel(dev, p, target) {
            if image.is_some() {
                stable = image;
            }
            n += 1;
            if !colors.contains(&px[0]) {
                colors.push(px[0]);
            }
            assert!(
                px[..3]
                    .iter()
                    .all(|&ch| ch >= toward_black(expected).saturating_sub(1)
                        && ch <= expected.saturating_add(1)),
                "Unexpected flash while {}: {px:?}",
                if open { "opening" } else { "closing" }
            );
            if px[0].abs_diff(target) <= 1 && first.is_none() {
                first = Some(from.elapsed().as_millis());
            }
        }
        pump(3);
    }
    assert_scene_isolated(owner);
    eprintln!(
        "  {} sampled frames={n}, gray={colors:?}, first stable shade observed ms={first:?}",
        if open { "open" } else { "close" }
    );
    assert!(
        n > 0 && first.is_some(),
        "No composed transition frame sampled"
    );
    stable.expect("No complete sample of settled scene")
}
unsafe fn own_modal(owner: H) -> H {
    let cls = wide("#32770");
    let title = wide("folio");
    let mut h = NIL;
    loop {
        h = FindWindowExW(NIL, h, cls.as_ptr(), title.as_ptr());
        if h.is_null() {
            return NIL;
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

fn luminance(dark: bool) -> u8 {
    let (bg, _, _) = crate::ui::palette(dark);
    let bytes = bg.to_le_bytes();
    assert_eq!(bytes[0], bytes[1]);
    assert_eq!(bytes[1], bytes[2]);
    bytes[0]
}
fn toward_black(rgb: u8) -> u8 {
    ((u16::from(rgb) * 178 + 127) / 255) as u8
}
fn require_gray(pixel: [u8; 4], gray: u8, why: &str) {
    assert!(
        pixel[..3].iter().all(|&p| p.abs_diff(gray) <= 1),
        "{why}: BGRA {pixel:?}, expected {gray}"
    );
    assert_eq!(pixel[3], 255);
}
unsafe fn editor_point(owner: H, edit: H) -> Point {
    let e = window(edit);
    let o = frame::bounds(owner).unwrap();
    Point {
        x: e.l - o.l + 42,
        y: e.b - o.t - 42,
    }
}

unsafe extern "system" fn sample_modal(owner: H, _msg: u32, id: usize, _time: u32) {
    let h = own_modal(owner);
    if h.is_null() {
        let expired = PROBE.with(|p| {
            p.borrow()
                .as_ref()
                .is_some_and(|p| p.ready.elapsed() > Duration::from_secs(5))
        });
        if expired {
            KillTimer(owner, id);
            PostQuitMessage(0);
        }
        return;
    }
    KillTimer(owner, id);
    let result = std::panic::catch_unwind(|| {
        let (dev, st, edit, peer, dark, plain, max, ready) = PROBE.with(|p| {
            let p = p.borrow();
            let x = p.as_ref().unwrap();
            (
                &*x.device, &*x.stream, x.edit, x.peer, x.dark, x.plain, x.max, x.ready,
            )
        });
        assert!(
            APP.with(|a| a.try_borrow().is_err()),
            "The close path isn't holding App"
        );
        assert_eq!(IsWindowEnabled(owner), 0);
        assert_eq!(GetActiveWindow(), h, "Native modal never became active");
        // Force Windows to repaint the actual faulting control. It requests
        // WM_CTLCOLOREDIT/WM_CTLCOLORSTATIC synchronously on this path.
        redraw(edit);
        UpdateWindow(edit);
        let pt = editor_point(owner, edit);
        let legacy = std::env::var_os("FOLIO_QA_EXPECT_WHITE").is_some();
        let shot = if legacy {
            scene(owner, dev, st)
        } else {
            transition(owner, dev, st, pt, dark, true, ready)
        };
        let w = st.size.i as u32;
        let paper = pixel(&shot, w, pt.x, pt.y);
        let modal = frame::bounds(h).unwrap();
        let own = frame::bounds(owner).unwrap();
        let card = pixel(&shot, w, midpoint(modal).x - own.l, modal.t - own.t + 22);
        require_gray(
            card,
            if dark { 43 } else { 255 },
            "Expected the actual modal in the owner frame",
        );
        assert!(paper[0] < luminance(dark).saturating_add(1) || plain && dark);
        let mut material = Rc::default();
        let get = api!(
            dll("dwmapi.dll"),
            "DwmGetWindowAttribute",
            unsafe extern "system" fn(H, u32, *mut Rc, u32) -> i32
        );
        assert!(get(owner, 38, &mut material, 4) >= 0 && material.l == 4);
        eprintln!("open dark={dark} plain={plain} max={max}: BGRA paper={paper:?}, card={card:?}, attr={}, {} ms",material.l,ready.elapsed().as_millis());
        if dark && plain && !max {
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("qa");
            bmp(
                &dir,
                if legacy {
                    "modal-scene-before"
                } else {
                    "modal-scene-after"
                },
                &[shot],
                w,
            );
        }
        require_gray(
            paper,
            if legacy && plain && dark {
                178
            } else {
                toward_black(luminance(dark))
            },
            "Document paper with dim and modal",
        );
        if !legacy {
            SetActiveWindow(peer);
            assert_ne!(GetActiveWindow(), h, "Synthetic peer did not take focus");
            redraw(edit);
            UpdateWindow(edit);
            let shot = scene(owner, dev, st);
            let inactive = pixel(&shot, w, pt.x, pt.y);
            eprintln!("  after real modal deactivation: paper={inactive:?}");
            require_gray(
                inactive,
                toward_black(luminance(dark)),
                "Paper while the modal loses focus",
            );
            SetActiveWindow(h);
        }
    });
    PROBE.with(|p| {
        let mut p = p.borrow_mut();
        let data = p.as_mut().unwrap();
        data.output = Some(result);
        data.closing = Some(Instant::now());
    });
    post(h, WM_CLOSE, 0, 0);
}

unsafe extern "system" fn scene_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    let result = frame::proc(h, m, w, l);
    if m == WM_GETMINMAXINFO && l != 0 {
        // Use a real maximized HWND; reserve the shell's taskbar strip only
        // for this synthetic compositor target, not in the application.
        let mm = &mut *(l as *mut MinMax);
        let work = monitor(Point { x: 80, y: 80 });
        if work.h() > 500 {
            mm.max.y = (mm.max.y - px(68, GetDpiForWindow(h))).max(450);
        }
    }
    result
}

#[link(name = "gdi32")]
extern "system" {
    fn GetBkColor(dc: H) -> u32;
    fn GetTextColor(dc: H) -> u32;
}

#[test]
fn document_color_is_available_inside_a_nested_native_loop() {
    unsafe {
        let kind = "folio.Palette.Synthetic";
        assert!(init_class(kind, events::proc, NIL, 0));
        assert!(init_class(PANEL, events::panel_proc, NIL, 0));
        let root = std::env::temp_dir().join(format!("folio-modal-palette-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let h = create(
            0x08000080,
            kind,
            "folio palette test",
            0x02cf0000,
            Rc {
                l: 0,
                t: 0,
                r: 860,
                b: 500,
            },
            NIL,
            0,
        );
        let mut a = App::new(
            root.clone(),
            SessionStore::acquire(&root).unwrap(),
            Default::default(),
            Prefs::default(),
            true,
        );
        a.h = h;
        a.dpi = GetDpiForWindow(h).max(96);
        APP.with(|slot| *slot.borrow_mut() = Some(a));
        assert!(APP.with(|slot| slot.borrow_mut().as_mut().unwrap().start()));
        send(h, WM_COMMAND, 40005, 0); // native find panel and EDIT
        let dc = CreateCompatibleDC(NIL);
        assert!(!dc.is_null());
        for dark in [true, false, true] {
            send(h, WM_COMMAND, if dark { 40020 } else { 40019 }, 0);
            // A paint message from Windows can run while this borrow is held.
            APP.with(|slot| {
                let mut held = slot.borrow_mut();
                let a = held.as_mut().unwrap();
                assert!(!a.panel.is_null());
                let (document, fg, panel) = crate::ui::palette(dark);
                for (target, edit, bg, brush) in [
                    (h, a.edit(), document, a.bg),
                    (a.panel, a.find, panel, a.input_bg),
                ] {
                    for msg in [WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC] {
                        assert_eq!(send(target, msg, dc as _, edit as _), brush as _);
                        assert_eq!(GetBkColor(dc), bg);
                        assert_eq!(GetTextColor(dc), fg);
                    }
                }
            });
        }
        DeleteDC(dc);
        DestroyWindow(h);
        APP.with(|a| a.borrow_mut().take());
    }
}
#[test]
#[ignore = "opt-in WGC captures only the synthetic owner and its overlapping secondary windows"]
fn save_dialog_scene_compositor() {
    unsafe {
        let old = SetThreadDpiAwarenessContext(-4isize as H);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("qa")
            .join(format!("save-scene-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kind = "folio.Scene.Synthetic";
        assert!(init_class(kind, scene_proc, NIL, 0));
        let dev = Device::new();
        let cases: Vec<_> = if std::env::var_os("FOLIO_QA_EXPECT_WHITE").is_some() {
            vec![(true, true, false)]
        } else {
            [true, false]
                .into_iter()
                .flat_map(|dark| {
                    [true, false].into_iter().flat_map(move |plain| {
                        [false, true].into_iter().map(move |max| (dark, plain, max))
                    })
                })
                .collect()
        };
        let work = monitor(Point { x: 80, y: 80 });
        for (dark, plain, max) in cases {
            let subdir = dir.join(format!("{dark}-{plain}-{max}"));
            std::fs::create_dir_all(&subdir).unwrap();
            let mut app = App::new(
                subdir.clone(),
                SessionStore::acquire(&subdir).unwrap(),
                Default::default(),
                Prefs::default(),
                true,
            );
            let l = work.l + 28;
            let t = work.t + 28;
            let h = create(
                0x0088,
                kind,
                "folio composition fixture",
                0x02cf0000,
                Rc {
                    l,
                    t,
                    r: l + 760,
                    b: t + 450,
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
            app.prefs.theme = if dark { 2 } else { 1 };
            APP.with(|a| *a.borrow_mut() = Some(app));
            assert!(APP.with(|a| a.borrow_mut().as_mut().unwrap().start()));
            if !plain {
                send(h, WM_COMMAND, 40021, 0);
            }
            let edit = APP.with(|a| a.borrow().as_ref().unwrap().edit());
            let mut class = [0u16; 32];
            let n = GetClassNameW(edit, class.as_mut_ptr(), class.len() as _);
            assert!(n > 0);
            assert_eq!(
                String::from_utf16_lossy(&class[..n as usize]).eq_ignore_ascii_case("EDIT"),
                plain
            );
            let draft = wide("выв");
            send(edit, EM_REPLACESEL, 1, draft.as_ptr() as _);
            ShowWindow(h, if max { 3 } else { 4 });
            SetActiveWindow(h);
            SetWindowPos(h, -1isize as H, 0, 0, 0, 0, 0x213); // topmost, no activation/resize/move
            assert_eq!(IsZoomed(h) != 0, max);
            UpdateWindow(h);
            pump(65);
            let st = dev.open_with_secondary(h);
            let pt = editor_point(h, edit);
            let before = pixel(&scene(h, &dev, &st), st.size.i as u32, pt.x, pt.y);
            require_gray(before, luminance(dark), "Paper before modal");
            PROBE.with(|p| {
                *p.borrow_mut() = Some(Probe {
                    device: &dev,
                    stream: &st,
                    edit,
                    peer,
                    dark,
                    plain,
                    max,
                    ready: Instant::now(),
                    output: None,
                    closing: None,
                })
            });
            assert_ne!(SetTimer(h, 82, 16, sample_modal as H), 0);
            send(h, WM_COMMAND, 40010, 0); // CloseTab, no shortcut in the app code.
            let from = Instant::now();
            KillTimer(h, 82);
            assert!(own_modal(h).is_null());
            assert_ne!(IsWindowEnabled(h), 0);
            assert_eq!(text(edit), "выв", "Cancel lost the test document");
            let completion = PROBE.with(|p| p.borrow_mut().take()).unwrap();
            let outcome = completion.output.expect("No actual dialog was captured");
            let after_frame =
                if outcome.is_ok() && std::env::var_os("FOLIO_QA_EXPECT_WHITE").is_none() {
                    transition(h, &dev, &st, pt, dark, false, completion.closing.unwrap())
                } else {
                    scene(h, &dev, &st)
                };
            let after = pixel(&after_frame, st.size.i as u32, pt.x, pt.y);
            eprintln!("closed dark={dark} plain={plain} max={max}: before={before:?} after={after:?}, scene sample at {} ms",from.elapsed().as_millis());
            require_gray(after, luminance(dark), "Paper after modal");
            drop(st);
            DestroyWindow(h);
            DestroyWindow(peer);
            APP.with(|a| a.borrow_mut().take());
            pump(10);
            if let Err(e) = outcome {
                std::panic::resume_unwind(e);
            }
        }
        SetThreadDpiAwarenessContext(old);
    }
}
