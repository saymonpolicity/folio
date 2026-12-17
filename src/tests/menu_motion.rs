//! The owner and flyouts stay hidden: no global cursor or keyboard injection.
use super::{heading, is_open, key, menu_motion, progress, CURRENT, OPEN};
use crate::{app::APP, ui::Hit, win::*};
use std::{
    mem::zeroed,
    thread::sleep,
    time::{Duration, Instant},
};

#[link(name = "user32")]
extern "system" {
    fn PeekMessageW(m: *mut Msg, h: H, first: u32, last: u32, remove: u32) -> i32;
}
fn pack(p: Point) -> isize {
    p.x as u16 as isize | ((p.y as u16 as isize) << 16)
}
fn current() -> H {
    CURRENT.with(|c| c.borrow().as_ref().unwrap().h)
}
fn hit_point(hit: Hit) -> Point {
    let r = APP.with(|a| a.borrow().as_ref().unwrap().layout.rect(hit));
    Point {
        x: r.left + r.width() / 2,
        y: r.top + r.height() / 2,
    }
}
unsafe fn to_popup(h: H, next: Hit) -> isize {
    let mut p = hit_point(next);
    assert_ne!(ClientToScreen(h, &mut p), 0);
    assert_ne!(ScreenToClient(current(), &mut p), 0);
    pack(p)
}
fn verify_growth(h: H, name: Hit) {
    let (popup, full) = CURRENT.with(|c| {
        let c = c.borrow();
        let p = c.as_ref().unwrap();
        (p.h, p.full)
    });
    let area = window(popup);
    let mut wh = vec![(0u128, area.h())];
    let start = Instant::now();
    let mut shift = i32::MAX;
    while CURRENT.with(|c| c.borrow().as_ref().unwrap().reveal.is_some()) {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "no bounded animation"
        );
        unsafe {
            let mut m: Msg = zeroed();
            while PeekMessageW(&mut m, popup, 0, 0, 1) != 0 {
                DispatchMessageW(&m);
            }
        }
        let now = window(popup);
        assert_eq!((now.l, now.t, now.r), (area.l, area.t, area.r));
        let offset = CURRENT.with(|c| c.borrow().as_ref().unwrap().shift());
        assert!((0..=shift).contains(&offset));
        shift = offset;
        let last = wh.last().unwrap().1;
        assert!(now.h() >= last && now.h() <= full);
        if last != now.h() {
            wh.push((start.elapsed().as_millis(), now.h()))
        }
        sleep(Duration::from_millis(1));
    }
    assert_eq!(heading(h), Some(name));
    assert_eq!(window(popup).h(), full);
    if menu_motion() {
        assert!(wh.len() > 2, "no intermediate sizes: {wh:?}");
    }
    eprintln!("{name:?}: {wh:?}");
}
pub(super) unsafe fn menus(h: H) {
    let initial_focus = GetFocus();
    let initial_capture = GetCapture();
    let dpi = APP.with(|a| a.borrow().as_ref().unwrap().dpi);
    let saved_theme = APP.with(|a| a.borrow().as_ref().unwrap().dark);
    let menus = [Hit::File, Hit::Edit, Hit::View];
    // A press (not a release) opens File. Its initiating button-up
    // over the caption must not immediately close the new popup.
    send(h, WM_LBUTTONDOWN, 1, pack(hit_point(Hit::File)));
    assert_eq!(heading(h), Some(Hit::File));
    send(current(), WM_LBUTTONUP, 0, to_popup(h, Hit::File));
    verify_growth(h, Hit::File);
    for target in [Hit::Edit, Hit::View] {
        send(current(), WM_MOUSEMOVE, 0, to_popup(h, target));
        assert_eq!(heading(h), Some(target));
        verify_growth(h, target);
    }
    // An early action, navigation and Escape never have to wait for frames.
    assert!(key(37));
    assert_eq!(heading(h), Some(Hit::Edit));
    assert!(key(37));
    assert_eq!(heading(h), Some(Hit::File));
    assert!(key(39));
    assert_eq!(heading(h), Some(Hit::Edit));
    if !down(0x10) {
        assert!(key(9));
        assert_eq!(heading(h), Some(Hit::View));
    }
    assert!(key(27));
    assert!(!is_open());
    send(h, WM_COMMAND, 40011, 0);
    send(
        current(),
        WM_LBUTTONDOWN,
        1,
        pack(Point { x: -500, y: -500 }),
    );
    assert!(!is_open());
    send(h, WM_COMMAND, 40011, 0);
    send(current(), WM_LBUTTONDOWN, 1, to_popup(h, Hit::File));
    assert!(!is_open());
    for theme in [40019, 40020] {
        send(h, WM_COMMAND, theme, 0);
        for scale in [96, 120, 144, 192, 240] {
            APP.with(|a| {
                let mut a = a.borrow_mut();
                let a = a.as_mut().unwrap();
                a.dpi = scale;
                a.reflow();
            });
            for (i, target) in menus.into_iter().enumerate() {
                send(h, WM_COMMAND, 40011 + i, 0);
                assert_eq!(heading(h), Some(target));
                let p = window(current());
                let r = APP.with(|a| a.borrow().as_ref().unwrap().layout.rect(target));
                let mut bottom = Point {
                    x: r.left,
                    y: r.bottom,
                };
                ClientToScreen(h, &mut bottom);
                assert_eq!(p.t, bottom.y, "{target:?} at {scale}");
                // A closing command can cancel a reveal before its first frame.
                assert!(key(27));
                assert!(!is_open());
            }
        }
    }
    APP.with(|a| {
        let mut a = a.borrow_mut();
        let a = a.as_mut().unwrap();
        a.dpi = dpi;
        a.reflow();
    });
    send(h, WM_COMMAND, if saved_theme { 40020 } else { 40019 }, 0);
    APP.with(|a| {
        a.borrow()
            .as_ref()
            .unwrap()
            .menu(Hit::Edit, Some(Point { x: 55, y: 150 }))
    });
    CURRENT.with(|c| {
        let data = c.borrow();
        let popup = data.as_ref().unwrap();
        assert!(popup.heading.is_none() && popup.reveal.is_none());
    });
    assert!(key(27));
    assert_eq!(GetCapture(), initial_capture);
    assert_eq!(GetFocus(), initial_focus);
    eprintln!("PASS: press/release, hover switch, arrows/Tab/Escape, click-outside, 30 heading/theme/DPI cases, context menu excluded");
}

#[test]
fn easing_monotone_and_bounded() {
    assert_eq!(progress(Duration::ZERO), 0.);
    assert_eq!(progress(OPEN), 1.);
    let mut prev = 0.;
    for i in 1..=500 {
        let t = progress(Duration::from_millis(i));
        assert!((prev..=1.).contains(&t));
        prev = t;
    }
}
