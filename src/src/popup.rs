//! Small transient, menu-like window. Captures the pointer only while open.
use crate::{
    app::{supports_motion, APP},
    frame_clock::{Clock, FRAME, WATCH},
    ui::Hit,
    win::*,
};
use std::{
    cell::RefCell,
    mem::zeroed,
    time::{Duration, Instant},
};

const HEADINGS: [Hit; 3] = [Hit::File, Hit::Edit, Hit::View];
pub fn is_heading(hit: Hit) -> bool {
    HEADINGS.contains(&hit)
}
pub fn heading(owner: H) -> Option<Hit> {
    CURRENT.with(|state| {
        let data = state.try_borrow().ok()?;
        data.as_ref().filter(|p| p.owner == owner)?.heading
    })
}
fn switch_to(owner: H, next: Hit, focus_first: bool) {
    if let Some(i) = HEADINGS.iter().position(|&h| h == next) {
        send(owner, WM_COMMAND, 40011 + i, 0);
        if focus_first && heading(owner) == Some(next) {
            key(40);
        }
    }
}

#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, data: H, flags: u32) -> i32;
}
fn menu_motion() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(0x1002, 0, &mut enabled as *mut _ as _, 0);
    }
    enabled != 0 && supports_motion()
}

// ShowPopup/Primary translation measured with AnimationMetrics, not a
// recording of Notepad. Solve the Bezier's X for time, rather than using
// its parameter as time. The menu grows below its title without scaling text.
const OPEN: Duration = Duration::from_millis(367);
fn progress(elapsed: Duration) -> f64 {
    if elapsed >= OPEN {
        return 1.;
    }
    if elapsed.is_zero() {
        return 0.;
    }
    let x = elapsed.as_secs_f64() / OPEN.as_secs_f64();
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..18 {
        let t = (lo + hi) * 0.5;
        if t * (0.3 + 0.7 * t * t) < x {
            lo = t
        } else {
            hi = t
        }
    }
    let t = (lo + hi) * 0.5;
    t * (2.7 + t * (-2.4 + 0.7 * t))
}
struct Reveal {
    clock: Clock,
    start: Instant,
    last: Instant,
    shift: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    None,
    New,
    NewMd,
    NewWindow,
    Open,
    CancelOpen,
    Recent,
    ClearRecent,
    OpenRecent(usize),
    Save,
    SaveAs,
    SaveAll,
    PageSetup,
    Print,
    CloseTab,
    CloseWindow,
    Exit,
    Undo,
    Cut,
    Copy,
    Paste,
    Delete,
    Find,
    Next,
    Previous,
    Replace,
    GoTo,
    SelectAll,
    Date,
    Font,
    ShowZoom,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Status,
    Wrap,
    Formatting,
    Markdown,
    Case,
    Cycle,
    Theme(u8),
    OpenMode(bool),
    SessionMode(bool),
    RecentMode,
    Encoding(usize),
    Eol(usize),
    Heading(usize),
    List(usize),
    Bold,
    Italic,
    Strike,
    Link,
    Image,
    Table,
    Clear,
    Settings,
    Duplicate,
    EditMenu,
    Correction(usize),
    CloseOthers,
}
#[derive(Clone)]
pub struct Row {
    pub cmd: Cmd,
    pub label: String,
    pub key: &'static str,
    pub glyph: &'static str,
    pub enabled: bool,
    pub check: bool,
}
impl Row {
    pub fn new(cmd: Cmd, label: impl Into<String>, key: &'static str, glyph: &'static str) -> Self {
        Self {
            cmd,
            label: label.into(),
            key,
            glyph,
            enabled: true,
            check: false,
        }
    }
    pub fn line() -> Self {
        Self {
            cmd: Cmd::None,
            label: String::new(),
            key: "",
            glyph: "",
            enabled: false,
            check: false,
        }
    }
    pub fn enable(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }
    pub fn checked(mut self, value: bool) -> Self {
        self.check = value;
        self
    }
}
struct Popup {
    owner: H,
    h: H,
    rows: Vec<Row>,
    active: Option<usize>,
    dpi: u32,
    dark: bool,
    offset: i32,
    total: i32,
    heading: Option<Hit>,
    full: i32,
    reveal: Option<Reveal>,
    pressed: Option<(usize, i32, i32)>,
}
thread_local! {static CURRENT:RefCell<Option<Popup>>=const{RefCell::new(None)};static LAST:RefCell<Option<Cmd>>=const{RefCell::new(None)};}
pub fn take() -> Option<Cmd> {
    LAST.with(|x| x.borrow_mut().take())
}
pub fn is_open() -> bool {
    CURRENT.with(|c| c.try_borrow().is_ok_and(|p| p.is_some()))
}
pub fn close() {
    let prev = CURRENT.with(|c| c.try_borrow_mut().ok().and_then(|mut p| p.take()));
    if let Some(p) = prev {
        unsafe {
            if GetCapture() == p.h {
                ReleaseCapture();
            }
            DestroyWindow(p.h);
            redraw(p.owner)
        }
    }
}
fn execute(c: Cmd) {
    let h = CURRENT.with(|x| x.borrow().as_ref().map(|p| p.owner));
    close();
    if let Some(h) = h {
        if c != Cmd::None {
            LAST.with(|x| *x.borrow_mut() = Some(c));
            post(h, WM_ACTION, 0, 0)
        }
    }
}
fn height(r: &Row, dpi: u32) -> i32 {
    px(if r.cmd == Cmd::None { 9 } else { 34 }, dpi)
}
pub fn open(
    owner: H,
    name: &str,
    rows: Vec<Row>,
    anchor: Point,
    dpi: u32,
    dark: bool,
    align_right: bool,
) {
    open_at(owner, name, rows, anchor, dpi, dark, align_right, None)
}
pub fn open_at(
    owner: H,
    name: &str,
    rows: Vec<Row>,
    mut anchor: Point,
    dpi: u32,
    dark: bool,
    align_right: bool,
    heading: Option<Hit>,
) {
    close();
    if rows.is_empty() {
        return;
    }
    let area = monitor(anchor);
    let total = px(8, dpi) + rows.iter().map(|r| height(r, dpi)).sum::<i32>();
    let mut h = total.min((area.h() - px(16, dpi)).max(80));
    let w = px(
        rows.iter()
            .map(|r| {
                let n = r.label.chars().count() as i32;
                let k = r.key.len() as i32;
                ((n * 8 + k * 8) + 80).clamp(186, 460)
            })
            .max()
            .unwrap_or(225),
        dpi,
    )
    .min(area.w());
    if align_right {
        anchor.x -= w
    }
    let below = area.b - anchor.y - 4;
    let downward = heading.is_some() && below >= px(76, dpi);
    if downward {
        h = h.min(below);
    } else if anchor.y + h > area.b - 4 {
        anchor.y = (anchor.y - h).max(area.t + 4)
    }
    let l = anchor.x.clamp(area.l, (area.r - w).max(area.l));
    let t = anchor.y.clamp(area.t, (area.b - h).max(area.t));
    let window = create(
        0x08000080,
        POPUP,
        name,
        WS_POPUP,
        Rc {
            l,
            t,
            r: l + w,
            b: t + h,
        },
        owner,
        0,
    );
    if window.is_null() {
        return;
    }
    dwm(window, 20, dark as i32);
    dwm(window, 33, 2);
    dwm(window, 34, if dark { 0x464646 } else { 0xdcdcdc });
    let visible = unsafe { IsWindowVisible(owner) != 0 };
    let mut initial = h;
    let mut reveal = None;
    if (visible || cfg!(test)) && downward && menu_motion() {
        if let Some(clock) = Clock::start(window) {
            initial = px(2, dpi).max(1);
            let now = Instant::now();
            reveal = Some(Reveal {
                clock,
                start: now,
                last: now,
                shift: px(50, dpi),
            });
        }
    }
    CURRENT.with(|c| {
        *c.borrow_mut() = Some(Popup {
            owner,
            h: window,
            rows,
            active: None,
            dpi,
            dark,
            offset: 0,
            total,
            heading,
            full: h,
            reveal,
            pressed: None,
        })
    });
    unsafe {
        if !visible {
            // Hidden test windows exercise the production clock and geometry
            // but must never capture the system pointer.
            if cfg!(test) {
                SetWindowPos(window, NIL, l, t, w, initial, 0x14);
            }
            return;
        }
        SetWindowPos(window, NIL, l, t, w, initial, 0x50);
        if heading.is_some() {
            redraw(owner);
        }
        SetCapture(window);
        UpdateWindow(window);
    }
}
impl Popup {
    fn shift(&self) -> i32 {
        self.reveal.as_ref().map_or(0, |r| r.shift)
    }
    fn resize(&mut self, height: i32) {
        let r = client(self.h);
        if r.h() != height {
            // No move, z-order or activation. The top edge stays attached.
            unsafe {
                SetWindowPos(self.h, NIL, 0, 0, r.w(), height, 0x16 | 0x100);
            }
        }
        redraw(self.h);
    }
    fn finish(&mut self) {
        if self.reveal.take().is_some() {
            self.resize(self.full);
        }
    }
    fn tick(&mut self, timer: bool, id: usize) -> bool {
        let Some(r) = &mut self.reveal else {
            return false;
        };
        if timer {
            if r.last.elapsed() < Duration::from_millis(35) {
                return false;
            }
        } else if !r.clock.ready(id) {
            return false;
        }
        r.last = Instant::now();
        let k = progress(r.last.saturating_duration_since(r.start));
        let height =
            ((self.full as f64 * k).round() as i32).clamp(px(2, self.dpi).max(1), self.full);
        let shift = (px(50, self.dpi) as f64 * (1. - k)).round() as i32;
        if height == self.full && shift == 0 {
            self.finish()
        } else if r.shift != shift || height != client(self.h).h() {
            r.shift = shift;
            self.resize(height);
        } else {
            return false;
        }
        true
    }
    fn over_heading(&self, x: i32, y: i32) -> Option<Hit> {
        self.heading?;
        let mut pt = Point { x, y };
        unsafe {
            if ClientToScreen(self.h, &mut pt) == 0 || ScreenToClient(self.owner, &mut pt) == 0 {
                return None;
            }
        }
        APP.with(|a| {
            let a = a.try_borrow().ok()?;
            let hit = a.as_ref()?.layout.hit(pt.x, pt.y);
            is_heading(hit).then_some(hit)
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let r = client(self.h);
        if x < 0 || x >= r.r || y < 0 || y >= r.b {
            return None;
        }
        let mut k = px(4, self.dpi) - self.offset - self.shift();
        for (i, row) in self.rows.iter().enumerate() {
            let end = k + height(row, self.dpi);
            if y >= k && y < end && row.enabled {
                return Some(i);
            }
            k = end
        }
        None
    }
    fn step(&mut self, dir: i32) {
        let n = self.rows.len() as i32;
        let mut i = self
            .active
            .map(|v| v as i32)
            .unwrap_or(if dir > 0 { -1 } else { 0 });
        for _ in 0..n {
            i = (i + dir).rem_euclid(n);
            if self.rows[i as usize].enabled {
                self.active = Some(i as _);
                break;
            }
        }
        self.reveal_selection();
    }
    fn reveal_selection(&mut self) {
        if let Some(i) = self.active {
            let t = px(4, self.dpi)
                + self.rows[..i]
                    .iter()
                    .map(|r| height(r, self.dpi))
                    .sum::<i32>();
            let b = t + height(&self.rows[i], self.dpi);
            if b - self.offset > client(self.h).h() && i > 0 {
                self.finish();
            }
            self.offset = self.offset.min(t).max(b - self.full).max(0);
        }
        redraw(self.h)
    }
    unsafe fn paint(&self, output: H) {
        let mut ps: Paint = zeroed();
        let dest = if output.is_null() {
            BeginPaint(self.h, &mut ps)
        } else {
            output
        };
        let r = client(self.h);
        let dc = CreateCompatibleDC(dest);
        let bmp = CreateCompatibleBitmap(dest, r.w(), r.h());
        let save = SelectObject(dc, bmp);
        let bg = if self.dark { 0x2c2c2c } else { 0xf9f9f9 };
        let main = if self.dark { 0xffffff } else { 0x1a1a1a };
        let sub = if self.dark { 0xcecece } else { 0x606060 };
        let off = if self.dark { 0x8a8a8a } else { 0x999999 };
        let hover = if self.dark { 0x3b3b3b } else { 0xececec };
        let sep = if self.dark { 0x404040 } else { 0xe3e3e3 };
        let d = |u| px(u, self.dpi);
        let background = CreateSolidBrush(bg);
        FillRect(dc, &r, background);
        DeleteObject(background);
        SetBkMode(dc, 1);
        let tf = CreateFontIndirectW(&log_font("Segoe UI Variable Text", d(14), false, false));
        let kf = CreateFontIndirectW(&log_font("Segoe UI Variable Small", d(12), false, false));
        let icons = CreateFontIndirectW(&log_font("Segoe Fluent Icons", d(16), false, false));
        let origin = SelectObject(dc, tf);
        let mut top = d(4) - self.offset - self.shift();
        for (i, row) in self.rows.iter().enumerate() {
            let bot = top + height(row, self.dpi);
            if bot >= 0 && top < r.b {
                if row.cmd == Cmd::None {
                    let br = CreateSolidBrush(sep);
                    let y = (top + bot) / 2;
                    FillRect(
                        dc,
                        &Rc {
                            l: d(7),
                            t: y,
                            r: r.r - d(7),
                            b: y + 1,
                        },
                        br,
                    );
                    DeleteObject(br);
                } else {
                    if self.active == Some(i) {
                        let br = CreateSolidBrush(hover);
                        let old = SelectObject(dc, br);
                        let pen = SelectObject(dc, GetStockObject(8));
                        RoundRect(dc, d(4), top, r.r - d(4), bot, d(8), d(8));
                        SelectObject(dc, pen);
                        SelectObject(dc, old);
                        DeleteObject(br);
                    }
                    let draw = |font: H, s: &str, l: i32, rr: i32, flags: u32, color: u32| {
                        if s.is_empty() {
                            return;
                        }
                        let txt = wide(s);
                        SelectObject(dc, font);
                        SetTextColor(dc, if row.enabled { color } else { off });
                        DrawTextW(
                            dc,
                            txt.as_ptr(),
                            -1,
                            &mut Rc {
                                l,
                                t: top,
                                r: rr,
                                b: bot,
                            },
                            0x24 | 0x800 | 0x8000 | flags,
                        );
                    };
                    draw(
                        icons,
                        if row.check { "\u{e73e}" } else { row.glyph },
                        d(10),
                        d(34),
                        1,
                        main,
                    );
                    let key_w = if row.key.is_empty() {
                        0
                    } else {
                        d(6 + row.key.len() as i32 * 7)
                    };
                    draw(tf, &row.label, d(42), r.r - d(16) - key_w, 0, main);
                    draw(kf, row.key, d(50), r.r - d(15), 2, sub);
                }
            }
            top = bot;
        }
        SelectObject(dc, origin);
        for f in [tf, kf, icons] {
            DeleteObject(f);
        }
        BitBlt(dest, 0, 0, r.w(), r.h(), dc, 0, 0, 0x00cc0020);
        SelectObject(dc, save);
        DeleteObject(bmp);
        DeleteDC(dc);
        if output.is_null() {
            EndPaint(self.h, &ps);
        }
    }
}
pub fn focus_checked() {
    CURRENT.with(|c| {
        if let Some(p) = c.borrow_mut().as_mut() {
            p.active = p.rows.iter().position(|r| r.check && r.enabled);
            if p.active.is_some() {
                p.reveal_selection();
            } else {
                p.step(1);
            }
        }
    });
}
pub fn key(k: usize) -> bool {
    if !is_open() {
        return false;
    }
    let mut choice = None;
    let mut switch = None;
    CURRENT.with(|c| {
        let mut p = c.borrow_mut();
        if let Some(p) = p.as_mut() {
            let forward = k == 39
                && p.active
                    .is_some_and(|i| matches!(p.rows[i].cmd, Cmd::Recent | Cmd::ShowZoom));
            if let Some(current) = p.heading.filter(|_| !forward && matches!(k, 9 | 37 | 39)) {
                let at = HEADINGS.iter().position(|&v| v == current).unwrap_or(0);
                let dir = if k == 37 || (k == 9 && down(0x10)) {
                    HEADINGS.len() - 1
                } else {
                    1
                };
                switch = Some((p.owner, HEADINGS[(at + dir) % HEADINGS.len()]));
                return;
            }
            match k {
                0x26 => p.step(-1),
                0x28 => p.step(1),
                0x24 => {
                    p.active = None;
                    p.step(1)
                }
                0x23 => {
                    p.active = None;
                    p.step(-1)
                }
                13 | 32 | 39 => choice = p.active.map(|i| p.rows[i].cmd),
                _ => choice = Some(Cmd::None),
            }
        }
    });
    if let Some((owner, next)) = switch {
        switch_to(owner, next, true);
    } else if let Some(cmd) = choice {
        execute(cmd)
    }
    true
}
pub unsafe extern "system" fn proc(h: H, m: u32, w: usize, l: isize) -> isize {
    if m == WM_ERASEBKGND {
        return 1;
    }
    if m == 0x21 {
        return 3;
    }
    if m == 0x215 || m == 0x1f || m == WM_CLOSE {
        if CURRENT.with(|c| {
            c.try_borrow()
                .is_ok_and(|d| d.as_ref().is_some_and(|p| p.h == h))
        }) {
            close()
        }
        return 0;
    }
    if m == FRAME || (m == WM_TIMER && w == WATCH) {
        let paint = CURRENT.with(|state| {
            state.try_borrow_mut().is_ok_and(|mut d| {
                d.as_mut()
                    .filter(|p| p.h == h)
                    .is_some_and(|p| p.tick(m == WM_TIMER, w))
            })
        });
        if paint {
            UpdateWindow(h);
        }
        return 0;
    }
    if !matches!(
        m,
        0x318
            | WM_PAINT
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_RBUTTONUP
            | WM_MOUSEMOVE
            | WM_MOUSEWHEEL
    ) {
        return DefWindowProcW(h, m, w, l);
    }
    let mut choice = None;
    let mut switch = None;
    let handled = CURRENT.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(p) = guard.as_mut() else {
            return false;
        };
        if p.h != h {
            return false;
        }
        match m {
            WM_PAINT => p.paint(NIL),
            0x318 if w != 0 => p.paint(w as H),
            0x318 => {}
            WM_MOUSEWHEEL => {
                p.finish();
                let d = (w >> 16) as i16 as i32;
                p.offset =
                    (p.offset - d * px(68, p.dpi) / 120).clamp(0, (p.total - client(h).h()).max(0));
                redraw(h)
            }
            _ => {
                let (x, y) = (x(l), y(l));
                let mut i = p.hit(x, y);
                if i.is_none() {
                    if let Some(hit) = p.over_heading(x, y) {
                        // SetCapture routes all input to this popup, including
                        // the release of the mouse that opened it.
                        if Some(hit) != p.heading && matches!(m, WM_MOUSEMOVE | WM_LBUTTONDOWN) {
                            switch = Some((p.owner, hit))
                        } else if m == WM_LBUTTONDOWN {
                            choice = Some(Cmd::None);
                        }
                        return true;
                    }
                }
                if p.active != i {
                    p.active = i;
                    redraw(h)
                }
                if m == WM_LBUTTONDOWN {
                    p.pressed = i.map(|v| (v, x, y));
                    if i.is_none() {
                        choice = Some(Cmd::None)
                    }
                }
                if m == WM_LBUTTONUP || m == WM_RBUTTONUP {
                    // A row can continue moving during a fast click. Keep the
                    // pressed command if the pointer did not move with it.
                    if let Some((v, xx, yy)) = p.pressed.take() {
                        if (x - xx).abs() <= px(3, p.dpi) && (y - yy).abs() <= px(3, p.dpi) {
                            i = Some(v);
                        }
                    }
                    choice = Some(i.map(|i| p.rows[i].cmd).unwrap_or(Cmd::None))
                }
            }
        }
        true
    });
    if let Some((owner, next)) = switch {
        switch_to(owner, next, false);
    } else if let Some(v) = choice {
        execute(v)
    }
    if handled {
        0
    } else {
        DefWindowProcW(h, m, w, l)
    }
}

#[cfg(test)]
#[path = "../tests/view_markdown.rs"]
mod view_markdown;

#[cfg(test)]
#[path = "../tests/menu_motion.rs"]
mod menu_motion_test;
