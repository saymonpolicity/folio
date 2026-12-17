//! Native modal save prompt with Win11-style client surfaces. Nothing is
//! allocated until a document actually needs confirmation.
use crate::win::*;
use std::{
    cell::Cell,
    mem::{size_of, zeroed},
    ptr::null,
};

const SAVE: usize = 1;
const CANCEL: usize = 2;
const DISCARD: usize = 7;
const WM_INITDIALOG: u32 = 0x110;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_MODAL_REFLOW: u32 = 0x8049;
const WM_NCDESTROY: u32 = 0x82;
const DWLP_USER: i32 = (2 * size_of::<isize>()) as i32;
const CALC: u32 = 0x400;
const WRAP: u32 = 0x10 | 0x0800 | 0x2000; // word break, no accelerator, EDIT rules
const TEXT: u32 = 0x20 | 0x04 | 0x0800; // single line, middle, no accelerator
const ID_TITLE: i32 = 3001;
const ID_BODY: i32 = 3002;
const BUTTONS: u32 = WS_CHILD | WS_VISIBLE | 0x00010000;
const SETPOS: u32 = 0x0214; // keep z-order, don't activate, keep owner z-order
type ButtonProc = unsafe extern "system" fn(H, u32, usize, isize, usize, usize) -> isize;

#[link(name = "user32")]
extern "system" {
    fn DialogBoxIndirectParamW(
        instance: H,
        template: *const u16,
        owner: H,
        proc: Proc,
        data: isize,
    ) -> isize;
    fn EndDialog(h: H, answer: isize) -> i32;
    fn GetDlgItem(h: H, id: i32) -> H;
    fn GetActiveWindow() -> H;
    fn SetLayeredWindowAttributes(h: H, key: u32, alpha: u8, flags: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, data: H, flags: u32) -> i32;
}
#[link(name = "comctl32")]
extern "system" {
    fn SetWindowSubclass(h: H, p: ButtonProc, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(h: H, p: ButtonProc, id: usize) -> i32;
    fn DefSubclassProc(h: H, m: u32, w: usize, l: isize) -> isize;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

pub fn confirm(owner: H, file: &str, dark: bool, ru: bool) -> Answer {
    let body = if ru {
        format!("Вы хотите сохранить изменения в файле {file}?")
    } else {
        format!("Do you want to save changes to {file}?")
    };
    let buttons = if ru {
        [
            (SAVE, "Сохранить", 101),
            (DISCARD, "Не сохранять", 108),
            (CANCEL, "Отмена", 90),
        ]
    } else {
        [
            (SAVE, "Save", 101),
            (DISCARD, "Don't save", 108),
            (CANCEL, "Cancel", 90),
        ]
    };
    match prompt(owner, &body, dark, &buttons) {
        1 => Answer::Save,
        7 => Answer::Discard,
        _ => Answer::Cancel,
    }
}
pub fn overwrite(owner: H, body: &str, dark: bool, ru: bool) -> bool {
    confirm_risky(
        owner,
        body,
        dark,
        if ru { "Заменить" } else { "Replace" },
        ru,
    )
}
pub fn stop_restoring(owner: H, body: &str, dark: bool, ru: bool) -> bool {
    confirm_risky(
        owner,
        body,
        dark,
        if ru { "Отключить" } else { "Turn off" },
        ru,
    )
}
fn confirm_risky(owner: H, body: &str, dark: bool, action: &str, ru: bool) -> bool {
    let cancel = if ru { "Отмена" } else { "Cancel" };
    let buttons = [(SAVE, action, 112), (CANCEL, cancel, 90)];
    // A destructive choice must not become the default.
    show(owner, body, dark, &buttons, CANCEL) == SAVE as isize
}
pub fn alert(owner: H, body: &str, dark: bool) {
    if prompt(owner, body, dark, &[(CANCEL, "OK", 90)]) == -1 {
        msg(owner, body, MB_ERROR);
    }
}
fn prompt(owner: H, body: &str, dark: bool, buttons: &[(usize, &str, i32)]) -> isize {
    show(owner, body, dark, buttons, buttons[0].0)
}

#[derive(Clone, Copy)]
struct Colors {
    content: u32,
    footer: u32,
    line: u32,
    border: u32,
    text: u32,
    primary: u32,
    primary_fg: u32,
    normal: u32,
    hover: u32,
    pressed: u32,
    button_border: u32,
    ring: u32,
    high: bool,
}
impl Colors {
    fn new(dark: bool) -> Self {
        #[repr(C)]
        struct Contrast {
            bytes: u32,
            flags: u32,
            scheme: H,
        }
        let mut hc = Contrast {
            bytes: size_of::<Contrast>() as u32,
            flags: 0,
            scheme: NIL,
        };
        if unsafe { SystemParametersInfoW(0x42, hc.bytes, (&mut hc as *mut Contrast).cast(), 0) }
            != 0
            && hc.flags & 1 != 0
        {
            let c = |id| unsafe { GetSysColor(id) };
            return Self {
                content: c(5),
                footer: c(5),
                line: c(8),
                border: c(8),
                text: c(8),
                primary: c(13),
                primary_fg: c(14),
                normal: c(15),
                hover: c(15),
                pressed: c(15),
                button_border: c(18),
                ring: c(8),
                high: true,
            };
        }
        if dark {
            Self {
                content: 0x2b2b2b,
                footer: 0x202020,
                line: 0x1d1d1d,
                border: 0x3d3d3d,
                text: 0xffffff,
                primary: 0xa1a5a6,
                primary_fg: 0x0a0a0a,
                normal: 0x2d2d2d,
                hover: 0x383838,
                pressed: 0x292929,
                button_border: 0x353535,
                ring: 0xffffff,
                high: false,
            }
        } else {
            Self {
                content: 0xffffff,
                footer: 0xf3f3f3,
                line: 0xe8e8e8,
                border: 0xd6d6d6,
                text: 0x1b1b1b,
                primary: 0x484848,
                primary_fg: 0xffffff,
                normal: 0xfdfdfd,
                hover: 0xf5f5f5,
                pressed: 0xe8e8e8,
                button_border: 0xd7d7d7,
                ring: 0x191919,
                high: false,
            }
        }
    }
}

struct State<'a> {
    owner: H,
    body: Vec<u16>,
    buttons: &'a [(usize, &'a str, i32)],
    default: usize,
    dark: bool,
    colors: Colors,
    dpi: Cell<u32>,
    pending_dpi: Cell<u32>,
    footer_top: Cell<i32>,
    hovered: Cell<H>,
    content: H,
    regular: Cell<H>,
    heading: Cell<H>,
}
impl Drop for State<'_> {
    fn drop(&mut self) {
        for h in [self.content, self.regular.get(), self.heading.get()] {
            if !h.is_null() {
                unsafe {
                    DeleteObject(h);
                }
            }
        }
    }
}

fn show(owner: H, body: &str, dark: bool, buttons: &[(usize, &str, i32)], default: usize) -> isize {
    let colors = Colors::new(dark);
    let state = State {
        owner,
        body: wide(body),
        buttons,
        default,
        dark,
        colors,
        dpi: Cell::new(96),
        pending_dpi: Cell::new(0),
        footer_top: Cell::new(0),
        hovered: Cell::new(NIL),
        content: unsafe { CreateSolidBrush(colors.content) },
        regular: Cell::new(NIL),
        heading: Cell::new(NIL),
    };
    // Native dialog management, including Tab/Shift+Tab, Enter, Esc, owner
    // disable/enable, and standard BUTTON accessibility through UIA/MSAA.
    #[repr(align(4))]
    struct Template([u16; 17]);
    let template = Template([
        0,
        ((WS_POPUP | 0x00800000 | 0x02000000) >> 16) as u16, // BORDER | CLIPCHILDREN
        0x0080,
        0, // WS_EX_TOOLWINDOW: no independent taskbar entry
        0,
        0,
        0,
        128,
        96, // children are laid out at the owner's DPI in WM_INITDIALOG
        0,
        0,
        b'f' as u16,
        b'o' as u16,
        b'l' as u16,
        b'i' as u16,
        b'o' as u16,
        0,
    ]);
    unsafe {
        let previous_focus = GetFocus();
        let dim = if colors.high { NIL } else { dim_owner(owner) };
        let answer = DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template.0.as_ptr(),
            owner,
            dialog_proc,
            &state as *const State<'_> as isize,
        );
        if !dim.is_null() {
            DestroyWindow(dim);
        }
        if !previous_focus.is_null() && IsWindow(previous_focus) != 0 && GetActiveWindow() == owner
        {
            SetFocus(previous_focus);
        }
        redraw(owner);
        answer
    }
}

unsafe fn owner_bounds(h: H) -> Rc {
    crate::frame::bounds(h).unwrap_or_else(|| window(h))
}
unsafe fn shown_to_user(h: H) -> bool {
    IsWindowVisible(h) != 0 && !MonitorFromWindow(h, 0).is_null()
}
const DIM_CLASS: &str = "folio.ModalDim.v1";
unsafe fn dim_owner(owner: H) -> H {
    if IsWindowVisible(owner) == 0 {
        return NIL;
    }
    init_class(DIM_CLASS, dim_proc, NIL, 0);
    let r = owner_bounds(owner);
    let h = create(
        0x080800a0,
        DIM_CLASS,
        "",
        WS_POPUP | 0x08000000,
        r,
        owner,
        0,
    );
    // LAYERED | NOACTIVATE | TRANSPARENT | TOOLWINDOW; disabled and click-through.
    if h.is_null() {
        return h;
    }
    if SetLayeredWindowAttributes(h, 0, 77, 2) == 0 {
        DestroyWindow(h);
        return NIL;
    }
    if IsZoomed(owner) == 0 {
        let p = px(16, GetDpiForWindow(owner).max(96));
        let clip = CreateRoundRectRgn(0, 0, r.w() + 1, r.h() + 1, p, p);
        if !clip.is_null() && SetWindowRgn(h, clip, 0) == 0 {
            DeleteObject(clip);
        }
    }
    ShowWindow(h, 4);
    h
}
unsafe extern "system" fn dim_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_NCHITTEST => -1,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut p: Paint = zeroed();
            let dc = BeginPaint(h, &mut p);
            let black = CreateSolidBrush(0);
            FillRect(dc, &p.rect, black);
            DeleteObject(black);
            EndPaint(h, &p);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> Rc {
    Rc { l, t, r, b }
}
unsafe fn place(h: H, b: Rc) {
    if !h.is_null() {
        SetWindowPos(h, NIL, b.l, b.t, b.w(), b.h(), SETPOS);
    }
}
unsafe fn fill(dc: H, r: Rc, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
unsafe fn layout(h: H, s: &State, dpi: u32) {
    s.dpi.set(dpi.clamp(48, 768));
    let d = |v| px(v, s.dpi.get());
    let regular = CreateFontIndirectW(&log_font("Segoe UI Variable Text", d(14), false, false));
    let mut heading_font = log_font("Segoe UI Variable Text Semibold", d(20), false, false);
    heading_font.weight = 600;
    let title = CreateFontIndirectW(&heading_font);
    let prior = [s.regular.replace(regular), s.heading.replace(title)];
    let dc = GetDC(h);
    let original = SelectObject(dc, regular);
    let o = owner_bounds(s.owner);
    let work = monitor(Point {
        x: o.l + o.w() / 2,
        y: o.t + o.h() / 2,
    });
    let max = (work.w() - d(20)).max(d(200)).min(d(530));
    let pad = d(24);
    let labels = s
        .buttons
        .iter()
        .map(|&(_, caption, min)| {
            let mut r = rect(0, 0, 0, 0);
            DrawTextW(dc, wide(caption).as_ptr(), -1, &mut r, CALC | 0x20 | 0x0800);
            (r.w() + d(20)).max(d(min))
        })
        .collect::<Vec<_>>();
    let mut wanted = rect(0, 0, 0, 0);
    DrawTextW(dc, s.body.as_ptr(), -1, &mut wanted, CALC | 0x20 | 0x0800);
    let gap = d(8);
    let sum = labels.iter().sum::<i32>() + gap * (labels.len() as i32 - 1);
    let min_body = sum.max(d(315));
    // A half-pixel font rounding difference can be absorbed by the right
    // padding on a short title; don't widen the whole card for a few pixels.
    let snug = wanted.w() <= min_body + d(6);
    let width = (if snug {
        min_body
    } else {
        wanted.w().max(min_body)
    } + 2 * pad)
        .min(max);
    let inner = width - 2 * pad;
    let text_width = if snug {
        wanted.w().clamp(inner, inner + d(6))
    } else {
        inner
    };
    let stack = sum > inner;
    let mut measure = rect(0, 0, text_width, 0);
    DrawTextW(dc, s.body.as_ptr(), -1, &mut measure, CALC | WRAP);
    SelectObject(dc, original);
    ReleaseDC(h, dc);

    let max_h = (work.h() - 6).max(80);
    let vpad = pad.min(max_h / 12);
    let title_h = d(28).min(max_h / 8);
    let top = vpad + d(2).min(max_h / 24);
    let text_top = vpad + title_h + d(12).min(max_h / 13);
    let body_bottom = (vpad - d(4)).max(0);
    let count = s.buttons.len() as i32;
    let rows = if stack { count } else { 1 };
    let btn_h = d(32).min(max_h / (rows * 3));
    let vgap = gap.min(max_h / 20);
    let footer_h = d(1) + 2 * vpad + rows * btn_h + (rows - 1) * vgap;
    let max_text_h = (max_h - text_top - body_bottom - footer_h).max(1);
    let text_h = measure.h().max(d(22)).min(max_text_h);
    let cut = text_top + text_h + body_bottom;
    let height = cut + footer_h;
    s.footer_top.set(cut);
    // Account for the actual system border, not a precomputed DPI guess.
    let old = window(h);
    let c = client(h);
    let outer_w = width + (old.w() - c.w()).max(0);
    let outer_h = height + (old.h() - c.h()).max(0);
    let x = (o.l + (o.w() - outer_w) / 2).clamp(work.l, (work.r - outer_w).max(work.l));
    let y = (o.t + (o.h() - outer_h) / 2).clamp(work.t, (work.b - outer_h).max(work.t));
    // A hidden owner also means a non-activating, offscreen dialog. Used by our
    // isolated integration harness; none of its synthetic prompts steal focus.
    let hidden = !shown_to_user(s.owner);
    let (x, y) = if hidden {
        (work.l - outer_w - 5000, work.t - outer_h - 5000)
    } else {
        (x, y)
    };
    place(h, rect(x, y, x + outer_w, y + outer_h));

    let t = GetDlgItem(h, ID_TITLE);
    let b = GetDlgItem(h, ID_BODY);
    place(t, rect(pad, top, width - pad, top + title_h));
    place(b, rect(pad, text_top, pad + text_width, text_top + text_h));
    send(t, WM_SETFONT, title as _, 0);
    send(b, WM_SETFONT, regular as _, 0);
    let mut left = pad;
    let mut y = cut + d(1) + vpad;
    let ring = d(3).max(1);
    for (i, &(id, _, _)) in s.buttons.iter().enumerate() {
        let button = GetDlgItem(h, id as _);
        let w = if stack {
            inner
        } else {
            labels[i] + (inner - sum) / count + if i == 0 { (inner - sum) % count } else { 0 }
        };
        place(
            button,
            rect(left - ring, y - ring, left + w + ring, y + btn_h + ring),
        );
        send(button, WM_SETFONT, regular as _, 0);
        redraw(button);
        if stack {
            y += btn_h + vgap;
        } else {
            left += w + gap;
        }
    }
    for h in prior {
        if !h.is_null() {
            DeleteObject(h);
        }
    }
    redraw(h);
}
unsafe fn state(h: H) -> Option<&'static State<'static>> {
    (GetWindowLongPtrW(h, DWLP_USER) as *const State<'static>).as_ref()
}
unsafe extern "system" fn dialog_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG && l != 0 {
        let s = &*(l as *const State<'_>);
        SetWindowLongPtrW(h, DWLP_USER, l);
        dwm(h, 20, s.dark as i32);
        dwm(h, 33, 2);
        dwm(h, 34, s.colors.border as i32);
        if !shown_to_user(s.owner) {
            SetWindowLongPtrW(h, -20, GetWindowLongPtrW(h, -20) | 0x08000000);
        }
        // A real STATIC carries the name/description to assistive software.
        for (id, t) in [(ID_TITLE, "folio"), (ID_BODY, "")] {
            let label = create(
                0,
                "STATIC",
                t,
                WS_CHILD | WS_VISIBLE | 0x80,
                Rc::default(),
                h,
                id as _,
            );
            if label.is_null() {
                EndDialog(h, -1);
                return 1;
            }
            if id == ID_BODY {
                SetWindowTextW(label, s.body.as_ptr());
            }
        }
        for &(id, t, _) in s.buttons {
            let btn = create(0, "BUTTON", t, BUTTONS, Rc::default(), h, id);
            if btn.is_null() {
                EndDialog(h, -1);
                return 1;
            }
            SetWindowSubclass(btn, button_proc, 1, 0);
        }
        layout(h, s, GetDpiForWindow(s.owner).max(96));
        send(h, 0x401, s.default, 0); // DM_SETDEFID
        if shown_to_user(s.owner) {
            SetFocus(GetDlgItem(h, s.default as _));
            return 0; // focus explicitly set
        }
        return 1;
    }
    let Some(s) = state(h) else {
        return 0;
    };
    match m {
        WM_COMMAND if w >> 16 == 0 => {
            let id = w & 0xffff;
            if id == CANCEL || s.buttons.iter().any(|b| b.0 == id) {
                EndDialog(h, id as _);
                return 1;
            }
        }
        WM_CLOSE => {
            EndDialog(h, CANCEL as _);
            return 1;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut p: Paint = zeroed();
            let dc = BeginPaint(h, &mut p);
            dialog_surface(h, dc, s);
            EndPaint(h, &p);
            return 1;
        }
        WM_PRINTCLIENT if w != 0 => {
            dialog_surface(h, w as H, s);
            return 1;
        }
        WM_CTLCOLORSTATIC => {
            SetBkColor(w as _, s.colors.content);
            SetTextColor(w as _, s.colors.text);
            return s.content as _;
        }
        0x02e0 => {
            // SetWindowPos can deliver this synchronously during layout.
            // Defer and coalesce, so the old pass cannot install freed fonts.
            let dpi = (w & 0xffff) as u32;
            if dpi != 0 && s.pending_dpi.replace(dpi) == 0 {
                if PostMessageW(h, WM_MODAL_REFLOW, 0, 0) == 0 {
                    s.pending_dpi.set(0);
                }
            }
            return 1;
        }
        WM_MODAL_REFLOW => {
            let dpi = s.pending_dpi.replace(0);
            if dpi != 0 && dpi != s.dpi.get() {
                layout(h, s, dpi);
            }
            return 1;
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(h, DWLP_USER, 0);
        }
        _ => {}
    }
    0
}
unsafe fn dialog_surface(h: H, dc: H, s: &State) {
    let r = client(h);
    let cut = s.footer_top.get().min(r.b);
    let line = (cut + px(1, s.dpi.get())).min(r.b);
    fill(dc, rect(0, 0, r.r, cut), s.colors.content);
    fill(dc, rect(0, cut, r.r, line), s.colors.line);
    fill(dc, rect(0, line, r.r, r.b), s.colors.footer);
}

unsafe fn round(dc: H, r: Rc, radius: i32, bg: u32, border: u32) {
    if r.w() <= 0 || r.h() <= 0 {
        return;
    }
    let b = CreateSolidBrush(bg);
    let p = CreatePen(0, 1, border);
    let ob = SelectObject(dc, b);
    let op = SelectObject(dc, p);
    RoundRect(dc, r.l, r.t, r.r, r.b, radius, radius);
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(p);
    DeleteObject(b);
}
fn inset(r: Rc, p: i32) -> Rc {
    rect(r.l + p, r.t + p, r.r - p, r.b - p)
}
unsafe fn button_surface(h: H, dc: H, s: &State) {
    let r = client(h);
    let d = |p| px(p, s.dpi.get());
    let c = s.colors;
    let primary =
        GetDlgCtrlID(h) as usize == s.default && s.default != CANCEL || s.buttons.len() == 1;
    let down = send(h, 0x00f2, 0, 0) & 4 != 0; // BM_GETSTATE / BST_PUSHED
    let hovered = s.hovered.get() == h;
    let active = GetFocus() == h;
    fill(dc, r, c.footer);
    let margin = d(3).max(1);
    if active {
        round(dc, r, d(14), c.ring, c.ring);
        round(dc, inset(r, d(2).max(1)), d(10), c.footer, c.footer);
    }
    let color = if primary {
        if c.high || !hovered && !down {
            c.primary
        } else {
            let adj = |v: u32| {
                if down {
                    v.saturating_sub(10)
                } else {
                    (v + 9).min(255)
                }
            };
            adj(c.primary & 255) | (adj((c.primary >> 8) & 255) << 8) | (adj(c.primary >> 16) << 16)
        }
    } else if down {
        c.pressed
    } else if hovered {
        c.hover
    } else {
        c.normal
    };
    let mut inner = inset(r, margin);
    round(
        dc,
        inner,
        d(8),
        color,
        if primary { color } else { c.button_border },
    );
    let old = SelectObject(dc, s.regular.get());
    SetTextColor(dc, if primary { c.primary_fg } else { c.text });
    SetBkMode(dc, 1);
    DrawTextW(dc, wide(&text(h)).as_ptr(), -1, &mut inner, TEXT | 1);
    SelectObject(dc, old);
}
unsafe extern "system" fn button_proc(
    h: H,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    _data: usize,
) -> isize {
    if m == WM_NCDESTROY {
        RemoveWindowSubclass(h, button_proc, id);
    }
    if let Some(s) = state(GetParent(h)) {
        match m {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut p: Paint = zeroed();
                let dc = BeginPaint(h, &mut p);
                button_surface(h, dc, s);
                EndPaint(h, &p);
                return 0;
            }
            WM_PRINTCLIENT if w != 0 => {
                button_surface(h, w as H, s);
                return 0;
            }
            WM_MOUSEMOVE if s.hovered.replace(h) != h => {
                let mut t = Track {
                    size: size_of::<Track>() as _,
                    flags: 2,
                    hwnd: h,
                    time: 0,
                };
                TrackMouseEvent(&mut t);
                redraw(h);
            }
            WM_MOUSELEAVE if s.hovered.get() == h => {
                s.hovered.set(NIL);
                redraw(h);
            }
            _ => {}
        }
    }
    let result = DefSubclassProc(h, m, w, l);
    if matches!(
        m,
        WM_SETFOCUS | 0x0008 | WM_LBUTTONDOWN | WM_LBUTTONUP | 0x001f | 0x0215 | 0x00f3 | 0x00f4
    ) {
        redraw(h);
    }
    result
}
