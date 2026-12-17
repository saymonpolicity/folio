//! Own-process Win32 regression. No mouse movement or messages to other apps.
//! Transparency plus WS_EX_NOACTIVATE keeps the synthetic window off the user's screen.
use crate::{
    app::{App, APP},
    events,
    settings::Prefs,
    storage::SessionStore,
    ui::{Hit, Rect},
    win::*,
};
use std::{mem::zeroed, time::SystemTime};

#[link(name = "user32")]
extern "system" {
    fn SetLayeredWindowAttributes(h: H, key: u32, alpha: u8, flags: u32) -> i32;
    fn GetUpdateRect(h: H, rect: *mut Rc, erase: i32) -> i32;
    fn PeekMessageW(m: *mut Msg, h: H, first: u32, last: u32, remove: u32) -> i32;
    fn SetThreadDpiAwarenessContext(c: H) -> H;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetPixel(dc: H, x: i32, y: i32) -> u32;
}
fn packed(x: i32, y: i32) -> isize {
    (x as u16 as isize) | ((y as u16 as isize) << 16)
}
fn control(k: Hit) -> Rect {
    APP.with(|p| p.borrow().as_ref().unwrap().layout.rect(k))
}
fn center(k: Hit) -> isize {
    let r = control(k);
    packed(r.left + r.width() / 2, r.top + r.height() / 2)
}
unsafe fn screen(h: H, k: Hit) -> isize {
    let r = control(k);
    let mut pt = Point {
        x: r.left + r.width() / 2,
        y: r.top + r.height() / 2,
    };
    assert_ne!(ClientToScreen(h, &mut pt), 0);
    packed(pt.x, pt.y)
}
unsafe fn sample(h: H, k: Hit) -> u32 {
    let rect = client(h);
    let dc = GetDC(h);
    let dst = CreateCompatibleDC(dc);
    let b = CreateCompatibleBitmap(dc, rect.w(), control(k).height() + 1);
    let old = SelectObject(dst, b);
    send(h, 0x318, dst as _, 4);
    let r = control(k);
    let rgb = GetPixel(dst, r.left + 4, r.height() / 2);
    SelectObject(dst, old);
    DeleteObject(b);
    DeleteDC(dst);
    ReleaseDC(h, dc);
    assert_ne!(rgb, 0xffffffff);
    rgb
}
unsafe fn pending(h: H, k: Hit) -> bool {
    let mut r: Rc = zeroed();
    let b = control(k);
    GetUpdateRect(h, &mut r, 0) != 0
        && r.l <= b.left
        && r.r >= b.right
        && r.t <= b.top
        && r.b >= b.bottom
}
unsafe fn posted_system(h: H, expected: usize) {
    let mut msg: Msg = zeroed();
    assert_ne!(
        PeekMessageW(&mut msg, h, WM_SYSCOMMAND, WM_SYSCOMMAND, 1),
        0
    );
    assert_eq!(msg.w & 0xfff0, expected);
    DispatchMessageW(&msg);
    UpdateWindow(h);
}
#[test]
fn caption_hover_boundaries_and_native_state() {
    unsafe {
        let prior = SetThreadDpiAwarenessContext(-4isize as H);
        let mut dir = std::env::temp_dir();
        dir.push(format!(
            "folio-caption-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SessionStore::acquire(&dir).unwrap();
        let mut a = App::new(dir, store, Default::default(), Prefs::default(), true);
        let class = "folio.Caption.Synthetic";
        assert!(init_class(class, events::proc, NIL, 8));
        let h = create(
            0x08080080,
            class,
            "folio synthetic",
            0x02cf0000,
            Rc {
                l: 20,
                t: 20,
                r: 1040,
                b: 720,
            },
            NIL,
            0,
        );
        assert!(!h.is_null());
        assert_ne!(SetLayeredWindowAttributes(h, 0, 0, 2), 0);
        a.h = h;
        a.dpi = GetDpiForWindow(h);
        eprintln!("caption dpi={} ws_ex_noactivate layered alpha=0", a.dpi);
        APP.with(|p| *p.borrow_mut() = Some(a));
        SetWindowPos(h, NIL, 0, 0, 0, 0, 0x37);
        assert!(APP.with(|p| p.borrow_mut().as_mut().unwrap().start()));
        ShowWindow(h, 4);
        UpdateWindow(h);
        for k in [Hit::Minimize, Hit::Maximize, Hit::Close] {
            assert_eq!(
                send(h, WM_NCHITTEST, 0, screen(h, k)),
                if k == Hit::Maximize { 9 } else { 1 }
            );
        }
        let base = sample(h, Hit::Close);
        for theme in [40019, 40020] {
            send(h, WM_COMMAND, theme, 0);
            let rest = sample(h, Hit::Close);
            send(h, WM_MOUSEMOVE, 0, center(Hit::Close));
            let red = sample(h, Hit::Close);
            assert_ne!(red, rest);
            assert_eq!(red, 0x001c2bc4);
            UpdateWindow(h);
            send(h, 0xa0, 9, screen(h, Hit::Maximize));
            let erased = pending(h, Hit::Close);
            eprintln!(
                "theme={theme} rest={rest:06x} hover={red:06x} previous rect invalidated={erased}"
            );
            assert!(
                erased,
                "Close → NC Maximize must repaint the old close rectangle"
            );
            assert_eq!(sample(h, Hit::Close), rest);
            send(h, WM_MOUSELEAVE, 0, 0);
            assert_eq!(
                APP.with(|p| p.borrow().as_ref().unwrap().hot),
                Hit::Maximize,
                "late client leave must not cancel non-client hover"
            );
            UpdateWindow(h);
            send(h, WM_MOUSEMOVE, 0, center(Hit::Minimize));
            assert!(pending(h, Hit::Maximize));
            send(h, 0x2a2, 0, 0);
            assert_eq!(
                APP.with(|p| p.borrow().as_ref().unwrap().hot),
                Hit::Minimize
            );
            send(h, WM_MOUSEMOVE, 0, center(Hit::Close));
            UpdateWindow(h);
            send(h, WM_MOUSELEAVE, 0, 0);
            assert!(pending(h, Hit::Close));
            assert_eq!(sample(h, Hit::Close), rest);
            send(h, WM_MOUSEMOVE, 0, center(Hit::Close));
            UpdateWindow(h);
            send(h, 0xa0, 2, 0);
            assert!(pending(h, Hit::Close));
            assert_eq!(sample(h, Hit::Close), rest);
            send(h, WM_LBUTTONDOWN, 1, center(Hit::Close));
            send(h, WM_MOUSEMOVE, 1, center(Hit::Minimize));
            assert_eq!(sample(h, Hit::Close), rest);
            send(h, WM_LBUTTONUP, 0, center(Hit::Minimize));
            send(h, WM_MOUSELEAVE, 0, 0);
        }
        assert_ne!(base, 0xffff_ffff);
        for cmd in [0xf030, 0xf120] {
            send(h, 0xa1, 9, screen(h, Hit::Maximize));
            send(h, WM_LBUTTONUP, 0, center(Hit::Maximize));
            posted_system(h, cmd);
            assert_eq!(IsZoomed(h) != 0, cmd == 0xf030);
            assert_eq!(APP.with(|p| p.borrow().as_ref().unwrap().pushed), Hit::None);
        }
        send(h, WM_LBUTTONDOWN, 1, center(Hit::Minimize));
        send(h, WM_LBUTTONUP, 0, center(Hit::Minimize));
        posted_system(h, 0xf020);
        assert_ne!(IsIconic(h), 0);
        ShowWindow(h, 4);
        assert_eq!(IsIconic(h), 0);
        send(h, WM_LBUTTONDOWN, 1, center(Hit::Close));
        send(h, WM_LBUTTONUP, 0, center(Hit::Close));
        let mut msg: Msg = zeroed();
        assert_ne!(PeekMessageW(&mut msg, h, WM_CLOSE, WM_CLOSE, 1), 0);
        DispatchMessageW(&msg);
        APP.with(|p| p.borrow_mut().take());
        SetThreadDpiAwarenessContext(prior);
    }
}
