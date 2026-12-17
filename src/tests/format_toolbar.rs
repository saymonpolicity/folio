//! Hidden-window production routing and responsive toolbar geometry.
use super::*;

const ACTIONS: [Hit; 8] = [
    Hit::Heading,
    Hit::List,
    Hit::Bold,
    Hit::Italic,
    Hit::Strike,
    Hit::Link,
    Hit::Table,
    Hit::ClearFormat,
];

#[test]
fn layout_is_independent_of_mode_and_scale() {
    use crate::ui::{layout, TabView, View};
    let tab = [TabView {
        title: "Untitled",
        dirty: false,
    }];
    for dpi in [96, 120, 137, 144, 192, 288] {
        let d = |i: i32| (i * dpi as i32 + 48) / 96;
        for ru in [true, false] {
            for width in [307, 320, 430, 460, 590, 650, 790, 815, 820, 962, 1250] {
                let w = d(width);
                let v = View {
                    tabs: &tab,
                    ru,
                    ..Default::default()
                };
                let a = layout(w, d(390), dpi, &v);
                assert_eq!(a.menu.height(), d(32));
                assert_eq!(a.editor.top, a.menu.bottom + 1);
                let controls = [Hit::File, Hit::Edit, Hit::View, Hit::More, Hit::Settings];
                let full = a.rect(Hit::Heading).width() > 0;
                assert_eq!(a.rect(Hit::More).width() > 0, !full);
                assert_eq!(a.rect(Hit::Settings).width() > 0, full);
                for i in [Hit::File, Hit::Edit, Hit::View] {
                    assert!(
                        a.rect(i).width() > 0,
                        "ru={ru} width={width} dpi={dpi} {i:?}"
                    );
                }
                let mut edge = 0;
                let mut offset = 0;
                for (hit, dip) in ACTIONS.into_iter().zip([56, 56, 32, 32, 32, 32, 56, 32]) {
                    let r = a.rect(hit);
                    if !full {
                        assert_eq!(r.width(), 0);
                        continue;
                    }
                    let start = (w - d(328)) / 2;
                    assert_eq!(r.left, start + d(offset));
                    offset += dip;
                    edge = r.right;
                    assert_eq!(edge, start + d(offset));
                    assert_eq!(r.height(), d(32));
                    for j in controls {
                        let other = a.rect(j);
                        if other.width() != 0 {
                            assert!(
                                r.right <= other.left || other.right <= r.left,
                                "ru={ru} dpi={dpi} {hit:?} {j:?}"
                            );
                        }
                    }
                    assert_eq!(a.hit(r.left + r.width() / 2, r.top + r.height() / 2), hit);
                }
                if full {
                    assert_eq!(edge - a.rect(Hit::Heading).left, d(328));
                }
                for markdown in [false, true] {
                    for formatting in [false, true] {
                        let b = layout(
                            w,
                            d(390),
                            dpi,
                            &View {
                                markdown,
                                formatting,
                                ..v
                            },
                        );
                        assert_eq!(a.editor, b.editor);
                        for hit in ACTIONS.into_iter().chain(controls) {
                            assert_eq!(a.rect(hit), b.rect(hit));
                        }
                    }
                }
            }
        }
    }
}

unsafe fn click(h: H, hit: Hit) {
    let r = APP.with(|p| p.borrow().as_ref().unwrap().layout.rect(hit));
    assert!(r.width() > 0 && r.height() > 0, "{hit:?} absent");
    let pos = (r.left + r.width() / 2) as isize | (((r.top + r.height() / 2) as isize) << 16);
    send(h, WM_LBUTTONDOWN, 1, pos);
    send(h, WM_LBUTTONUP, 0, pos);
}

unsafe fn first(h: H) {
    assert!(super::super::key(0x24)); // Home.
    assert!(super::super::key(13));
    let mut m: Msg = zeroed();
    assert_ne!(PeekMessageW(&mut m, h, WM_ACTION, WM_ACTION, 1), 0);
    DispatchMessageW(&m);
}

fn edit() -> H {
    APP.with(|p| p.borrow().as_ref().unwrap().edit())
}

fn prompt_only() {
    CURRENT.with(|p| {
        let b = p.borrow();
        let popup = b.as_ref().expect("explicit Markdown prompt");
        assert_eq!(popup.rows.len(), 1);
        assert_eq!(popup.rows[0].cmd, Cmd::Markdown);
        assert_eq!(popup.rows[0].label, "Включить Markdown");
        assert!(popup.rows[0].enabled);
    });
}

fn overflow_rows(markdown: bool) {
    CURRENT.with(|p| {
        let b = p.borrow();
        let rows = &b.as_ref().expect("format overflow").rows;
        for cmd in (0..7)
            .map(Cmd::Heading)
            .chain((0..4).map(Cmd::List))
            .chain([
                Cmd::Bold,
                Cmd::Italic,
                Cmd::Strike,
                Cmd::Link,
                Cmd::Table,
                Cmd::Image,
                Cmd::Clear,
            ])
        {
            assert_eq!(
                rows.iter()
                    .filter(|r| r.cmd == cmd && r.enabled == markdown)
                    .count(),
                1,
                "{cmd:?}, Markdown {markdown}"
            );
        }
        assert!(rows
            .iter()
            .any(|r| r.cmd == Cmd::Markdown && r.enabled && r.check == markdown));
        assert!(rows.iter().any(|r| r.cmd == Cmd::Settings && r.enabled));
    });
}

pub(super) unsafe fn native(h: H, original: &str) {
    assert_eq!(IsWindowVisible(h), 0);
    let old = edit();
    assert!(!rich::is_rich(old));
    select(old, 0, 2);
    for hit in ACTIONS {
        click(h, hit);
        prompt_only();
        assert_eq!(edit(), old);
        assert_eq!(selection(old), (0, 2));
        assert_eq!(text(old), original);
        super::super::close();
    }
    // Keyboard/automation uses the exact same dispatch guard.
    send(h, WM_COMMAND, 40022, 0);
    prompt_only();
    assert_eq!(text(old), original);
    super::super::close();
    click(h, Hit::Bold);
    first(h);
    let formatted = edit();
    assert!(rich::is_rich(formatted));
    assert_eq!(text(formatted), original, "enabling never replays Bold");
    select(formatted, 0, 2);
    click(h, Hit::Bold);
    let units = crate::editing::bounds(original, (0, 2));
    assert_eq!(
        text(formatted),
        format!("**{}**{}", &original[units.clone()], &original[units.end..])
    );
    click(h, Hit::Bold);
    assert_eq!(text(formatted), original, "toolbar toggles real emphasis");
    click(h, Hit::Table);
    CURRENT.with(|p| {
        let state = p.borrow();
        let rows = &state.as_ref().expect("insert flyout").rows;
        assert_eq!(
            rows.iter().map(|r| r.cmd).collect::<Vec<_>>(),
            vec![Cmd::Table, Cmd::Image]
        );
        assert!(rows.iter().all(|r| r.enabled));
    });
    let end = original.encode_utf16().count() as u32;
    select(formatted, end, end);
    first(h);
    assert!(text(formatted).starts_with(&format!("{original}\r\n\r\n| Столбец 1 |")));
    send(formatted, EM_UNDO, 0, 0);
    assert_eq!(text(formatted), original);
    SetWindowPos(h, NIL, 0, 0, 400, 420, 0x16);
    click(h, Hit::More);
    overflow_rows(true);
    first(h);
    assert!(!rich::is_rich(edit()));
    assert_eq!(text(edit()), original);
    click(h, Hit::More);
    overflow_rows(false);
    super::super::close();
}
