//! Wheel motion for the actual document HWND. EDIT has whole-line positions,
//! so we slide a native rendering of the page and one adjacent row. RichEdit
//! accepts pixel positions directly. Neither path rewrites text or selection.
use crate::{
    frame_clock::{Clock, FRAME, WATCH},
    rich,
    win::*,
};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    time::{Duration, Instant},
};

const CLIENT: u32 = 0x318;
const SB_VERT: i32 = 1;
const GET_POS: u32 = 0x4dd;
const SET_POS: u32 = 0x4de;
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Info {
    size: u32,
    mask: u32,
    min: i32,
    max: i32,
    page: u32,
    pos: i32,
    track: i32,
}
#[link(name = "user32")]
extern "system" {
    fn GetScrollInfo(h: H, bar: i32, info: *mut Info) -> i32;
    fn SystemParametersInfoW(action: u32, b: u32, p: H, flags: u32) -> i32;
    fn GetCurrentInputMessageSource(info: *mut [u32; 2]) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetTextMetricsW(dc: H, tm: *mut i32) -> i32;
    fn SaveDC(dc: H) -> i32;
    fn RestoreDC(dc: H, n: i32) -> i32;
    fn IntersectClipRect(dc: H, l: i32, t: i32, r: i32, b: i32) -> i32;
}
fn info(h: H) -> Option<Info> {
    let mut i = Info {
        size: size_of::<Info>() as _,
        mask: 7,
        ..Default::default()
    };
    if unsafe { GetScrollInfo(h, SB_VERT, &mut i) } == 0
        || i.page == 0
        || i.page > i32::MAX as u32
        || i.min != 0
    {
        return None;
    }
    Some(i)
}
impl Info {
    // RichEdit reports pixel content height, not the zero-based index of
    // the last row as EDIT does. Match WM_VSCROLL/SB_BOTTOM on both.
    fn end(self, rich: bool) -> i32 {
        self.max
            .saturating_sub(self.page as i32 - i32::from(!rich))
            .max(0)
    }
}
fn point(h: H) -> Point {
    let mut p = Point::default();
    send(h, GET_POS, 0, &mut p as *mut _ as _);
    p
}
fn rich_height(h: H) -> i32 {
    unsafe {
        let dc = GetDC(h);
        let font = send(h, 0x31, 0, 0) as H;
        let mut metrics = [0; 20];
        if !dc.is_null() {
            let old = if font.is_null() {
                NIL
            } else {
                SelectObject(dc, font)
            };
            GetTextMetricsW(dc, metrics.as_mut_ptr());
            if !old.is_null() {
                SelectObject(dc, old);
            }
            ReleaseDC(h, dc);
        }
        if metrics[0] > 0 {
            metrics[0]
        } else {
            px(19, GetDpiForWindow(h).max(96))
        }
    }
}
// On resize EDIT can report the entire client height, including a partial
// bottom row. Measure two adjacent *visual* lines instead of assuming that
// EM_GETRECT.height is always divisible by SCROLLINFO.nPage.
fn edit_height(h: H, first: i32, rich: bool) -> Option<i32> {
    let line_y = |n: i32| {
        let index = send(h, EM_LINEINDEX, n as usize, 0);
        if index < 0 {
            return None;
        }
        if rich {
            let mut p = Point { x: 0, y: i32::MIN };
            send(h, 0xd6, &mut p as *mut _ as usize, index);
            return (p.y != i32::MIN).then_some(p.y);
        }
        let pos = send(h, 0xd6, index as usize, 0);
        (pos != -1).then(|| y(pos))
    };
    let prior = if !rich && first > 0 { first - 1 } else { first };
    let dy = line_y(prior + 1)? - line_y(prior)?;
    (dy > 0).then_some(dy)
}
fn line_rect(h: H) -> Rc {
    let mut r = Rc::default();
    send(h, 0xb2, 0, &mut r as *mut _ as _); // EM_GETRECT
    r
}

// System setting 0 means off. Treat page mode as one visible page minus
// a context line; don't multiply by the angle twice, or lose sub-detents.
fn step(setting: u32, page: i32, line: i32) -> i32 {
    let full = page.saturating_sub(line).max(line);
    if setting == u32::MAX || setting >= page as u32 {
        full
    } else {
        (setting as i32).saturating_mul(line).min(full)
    }
}
fn discrete(device: u32, w: usize) -> bool {
    // IMDT_UNAVAILABLE is also what SendMessage delivers. Do not classify
    // identified precision touchpads, pens or touch gestures by delta size.
    matches!(device, 0 | 2) && w & 0x7f == 0 && (w >> 16) as i16 != 0
}

#[derive(Default, Clone, Copy)]
struct Motion {
    position: f64,
    goal: f64, // exact unrounded wheel destination, including sub-line remainder
    velocity: f64,
}
impl Motion {
    fn rest(pos: f64) -> Self {
        Self {
            position: pos,
            goal: pos,
            velocity: 0.,
        }
    }
    fn add(&mut self, delta: f64, end: f64) {
        self.goal = (self.goal + delta).clamp(0., end);
    }
    // Exact critically damped spring in seconds. Integer rounding is only
    // for the final native position and the pixels actually painted.
    fn advance(&mut self, dt: f64, dest: f64) -> bool {
        const OMEGA: f64 = 37.;
        let d = self.position - dest;
        let c = self.velocity + OMEGA * d;
        let decay = (-OMEGA * dt).exp();
        let next = (d + c * dt) * decay;
        self.velocity = (self.velocity - OMEGA * c * dt) * decay;
        if next.abs() < 0.48 || d * next <= 0. || dt >= 0.25 {
            self.position = dest;
            self.velocity = 0.;
            return false;
        }
        self.position = dest + next;
        true
    }
}

// The final row in the bitmap caches just the outgoing line. The rest is
// WM_PRINTCLIENT from the real EDIT (including native syntax/selection,
// horizontal scroll, line wrapping, font fallback and spelling marks).
struct Page {
    dc: H,
    bitmap: H,
    old: H,
    width: i32,
    height: i32,
    line: i32,
    edge: i32,
    shift: i32,
    caret: H,
}
impl Page {
    fn new(h: H, line: i32, height: i32) -> Option<Self> {
        let width = client(h).w();
        if width <= 0
            || line < 1
            || height < line
            || width as i64 * (height as i64 + line as i64) > 10_000_000
        {
            return None;
        }
        unsafe {
            let target = GetDC(h);
            if target.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(target);
            let bitmap = CreateCompatibleBitmap(target, width, height + line);
            ReleaseDC(h, target);
            let old = if dc.is_null() || bitmap.is_null() {
                NIL
            } else {
                SelectObject(dc, bitmap)
            };
            if old.is_null() || old as isize == -1 {
                if !dc.is_null() {
                    DeleteDC(dc);
                }
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                return None;
            }
            let caret = if GetFocus() == h && HideCaret(h) != 0 {
                h
            } else {
                NIL
            };
            let page = Self {
                dc,
                bitmap,
                old,
                width,
                height,
                line,
                edge: 0,
                shift: 0,
                caret,
            };
            page.capture(h);
            Some(page)
        }
    }
    fn capture(&self, h: H) {
        unsafe {
            let level = SaveDC(self.dc);
            if level != 0 {
                IntersectClipRect(self.dc, 0, 0, self.width, self.height);
            }
            send(h, CLIENT, self.dc as _, 4);
            if level != 0 {
                RestoreDC(self.dc, level);
            }
        }
    }
    fn update(&mut self, h: H, anchor: i32, y: i64) -> i32 {
        let line = i64::from(self.line);
        let offset = y - i64::from(anchor) * line;
        if offset == 0 || (offset.abs() <= line && offset.signum() == self.edge as i64) {
            self.shift = offset as i32;
            return anchor;
        }
        // Move the EDIT only at a whole-line boundary. Slide the bitmap
        // between the boundaries; EM_SETRECTNP here would rewrap the file.
        let down = offset > 0;
        let want = if down {
            (y + line - 1) / line
        } else {
            y / line
        } as i32;
        let by = want - anchor;
        let row = if down {
            (i64::from(by) - 1) * line
        } else {
            i64::from(self.height) + i64::from(by) * line
        };
        self.edge = 0;
        if (0..=i64::from(self.height - self.line)).contains(&row)
            && unsafe {
                BitBlt(
                    self.dc,
                    0,
                    self.height,
                    self.width,
                    self.line,
                    self.dc,
                    0,
                    row as i32,
                    0xcc0020,
                )
            } != 0
        {
            self.edge = if down { -1 } else { 1 };
        }
        send(h, EM_LINESCROLL, 0, by as _);
        let moved = send(h, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
        self.shift = if moved == want && self.edge != 0 {
            (y - moved as i64 * line) as i32
        } else {
            0
        };
        self.capture(h);
        moved
    }
    // Stop on the visual line underneath the mouse, not just the nearest
    // native boundary. Selection and hit testing stay with EDIT itself.
    fn click_delta(&self, py: i32) -> i32 {
        if !(0..self.height).contains(&py) {
            return 0;
        }
        (py + self.shift).div_euclid(self.line) - py / self.line
    }
    unsafe fn blit(&self, out: H) {
        let n = self.shift.abs();
        let top = if self.shift < 0 { n } else { 0 };
        let src = if self.shift > 0 { n } else { 0 };
        BitBlt(
            out,
            0,
            top,
            self.width,
            self.height - n,
            self.dc,
            0,
            src,
            0xcc0020,
        );
        if n != 0 {
            let (to, from) = if self.shift < 0 {
                (0, self.height + self.line - n)
            } else {
                (self.height - n, self.height)
            };
            BitBlt(out, 0, to, self.width, n, self.dc, 0, from, 0xcc0020);
        }
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            if !self.caret.is_null() {
                ShowCaret(self.caret);
            }
        }
    }
}

struct Gesture {
    clock: Clock,
    last: Instant,
    actual: i32, // native EDIT rows or RichEdit pixels
    unit: i32,   // distance in physical pixels per native coordinate
    amount: i32,
    direction: f64,
    curve: Motion,
    bitmap: Option<Page>,
    rich: bool,
}
impl Gesture {
    fn target(&self) -> f64 {
        (self.curve.goal / self.unit as f64).round() * self.unit as f64
    }
    fn native(&self) -> i32 {
        if self.rich {
            point(self.clock.hwnd).y
        } else {
            send(self.clock.hwnd, EM_GETFIRSTVISIBLELINE, 0, 0) as i32
        }
    }
    fn settle(&mut self) {
        let h = self.clock.hwnd;
        let to = (self.target() / self.unit as f64) as i32;
        if self.actual != to {
            if self.rich {
                let p = Point {
                    x: point(h).x,
                    y: to,
                };
                send(h, SET_POS, 0, &p as *const _ as _);
            } else {
                send(h, EM_LINESCROLL, 0, (to - self.actual) as _);
            }
            self.actual = self.native()
        }
    }
    fn tick(&mut self) -> bool {
        let h = self.clock.hwnd;
        if self.actual != self.native() {
            return false;
        }
        let Some(i) = info(h) else { return false };
        self.curve.goal = self
            .curve
            .goal
            .min(i.end(self.rich) as f64 * self.unit as f64);
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        if !self.curve.advance(dt, self.target()) {
            self.settle();
            return false;
        }
        let y = self.curve.position.round() as i64;
        if self.rich {
            let mut p = point(h);
            if p.y != y as i32 {
                p.y = y as i32;
                send(h, SET_POS, 0, &p as *const _ as _);
                self.actual = self.native();
            }
        } else if let Some(page) = self.bitmap.as_mut() {
            self.actual = page.update(h, self.actual, y);
        } else {
            let line = (self.curve.position / self.unit as f64).round() as i32;
            if line != self.actual {
                send(h, EM_LINESCROLL, 0, (line - self.actual) as _);
                self.actual = self.native();
            }
        }
        true
    }
}
#[derive(Default)]
struct State {
    live: Option<Gesture>,
    // Keep only a sub-line error after a completed detent; no timer,
    // document content or bitmap survives between gestures.
    carry: Option<(H, i32, f64)>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
impl State {
    fn stop(&mut self, h: H) {
        if self.carry.is_some_and(|(hw, ..)| hw == h) {
            self.carry = None;
        }
        if self.live.as_ref().is_some_and(|g| g.clock.hwnd == h) {
            self.live = None;
            redraw(h);
        }
    }
    fn wheel(&mut self, h: H, w: usize, device: u32) -> bool {
        if !discrete(device, w) || down(18) || super::composing(h) || !crate::app::supports_motion()
        {
            self.stop(h);
            return false;
        }
        let rich = rich::is_rich(h);
        let Some(s) = info(h).filter(|s| s.end(rich) > 0) else {
            self.stop(h);
            return false;
        };
        let notches = -((w >> 16) as i16 as f64) / 120.;
        if let Some(g) = self.live.as_mut() {
            if g.clock.hwnd == h && g.native() == g.actual {
                let px = notches * g.amount as f64;
                if notches.signum() != g.direction {
                    g.curve = Motion::rest(g.curve.position);
                    g.direction = notches.signum();
                }
                g.curve.add(px, s.end(rich) as f64 * g.unit as f64);
                return true;
            }
            let old = g.clock.hwnd;
            self.stop(old)
        }
        let mut lines = 0u32;
        if unsafe { SystemParametersInfoW(104, 0, &mut lines as *mut _ as _, 0) } == 0 || lines == 0
        {
            return false;
        }
        let first = send(h, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
        let line = edit_height(h, first, rich).unwrap_or_else(|| rich_height(h));
        let (unit, height, actual) = if rich {
            (1, s.page as i32, point(h).y)
        } else {
            let r = line_rect(h);
            let visible = r.b.min(client(h).h());
            if r.t != 0 || visible <= 0 {
                return false;
            }
            (line, visible, first)
        };
        if unit <= 0 || line <= 0 || actual < 0 {
            return false;
        }
        let amount = step(lines, height, line);
        let mut curve = Motion::rest(actual as f64 * unit as f64);
        if let Some((hw, old, remainder)) = self.carry.take() {
            if hw == h && old == actual {
                curve.goal += remainder
            }
        }
        curve.add(notches * amount as f64, s.end(rich) as f64 * unit as f64);
        if (curve.goal / unit as f64).round() == actual as f64 {
            self.carry = Some((h, actual, curve.goal - curve.position));
            return true;
        }
        let Some(clock) = Clock::start(h) else {
            return false;
        };
        let bitmap = if rich {
            None
        } else {
            Page::new(h, unit, height)
        };
        self.live = Some(Gesture {
            clock,
            actual,
            unit,
            amount,
            direction: notches.signum(),
            curve,
            bitmap,
            rich,
            last: Instant::now(),
        });
        true
    }
    fn notify(&mut self, h: H, id: usize, watchdog: bool) -> bool {
        let Some(g) = self.live.as_mut() else {
            return false;
        };
        if g.clock.hwnd != h {
            return false;
        }
        if watchdog {
            if g.last.elapsed() < Duration::from_millis(35) {
                return false;
            }
        } else if !g.clock.ready(id) {
            return false;
        }
        let redraw = g.bitmap.is_some();
        if !g.tick() {
            let error = g.curve.goal - g.actual as f64 * g.unit as f64;
            if error.abs() <= 0.5 * g.unit as f64 {
                self.carry = Some((h, g.actual, error));
            }
            self.live = None;
            return true;
        }
        redraw
    }
}
pub(super) fn filter(h: H, m: u32, w: usize, l: isize) -> bool {
    match m {
        WM_MOUSEWHEEL => {
            let mut source = [0u32; 2];
            unsafe {
                GetCurrentInputMessageSource(&mut source);
            }
            STATE.with(|s| {
                s.try_borrow_mut()
                    .is_ok_and(|mut s| s.wheel(h, w, source[0]))
            })
        }
        FRAME | WM_TIMER if m == FRAME || w == WATCH => {
            let refresh = STATE.with(|s| {
                s.try_borrow_mut()
                    .is_ok_and(|mut s| s.notify(h, w, m == WM_TIMER))
            });
            if refresh {
                redraw(h);
                unsafe {
                    UpdateWindow(h);
                }
            }
            true
        }
        WM_PAINT | CLIENT => STATE.with(|s| {
            let Ok(s) = s.try_borrow() else { return false };
            let Some(g) = s.live.as_ref().filter(|g| g.clock.hwnd == h) else {
                return false;
            };
            let Some(page) = g.bitmap.as_ref() else {
                return false;
            };
            unsafe {
                let mut ps: Paint = zeroed();
                let dc = if m == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    w as H
                };
                if !dc.is_null() {
                    page.blit(dc);
                }
                if m == WM_PAINT {
                    EndPaint(h, &ps);
                }
            }
            true
        }),
        WM_SIZE
        | WM_SETFONT
        | WM_KILLFOCUS
        | WM_CONTEXTMENU
        | WM_KEYDOWN
        | WM_SYSKEYDOWN
        | WM_DESTROY
        | EM_SETSEL
        | EM_LINESCROLL
        | EM_SCROLLCARET
        | EM_SETRECT
        | EM_SETMARGINS
        | EM_REPLACESEL
        | EM_UNDO
        | SET_POS
        | 0x82
        | 0x0c
        | 0x0b
        | 0x114
        | 0x115
        | 0xb4
        | 0xb5
        | 0x10d
        | 0x102
        | 0x20e
        | 0x201
        | 0x203
        | 0x204
        | 0x207
        | 0xa1
        | 0x300..=0x304
        | 0x1f
        | 0x1a
        | 0x18
            if m != 0x18 || w == 0 =>
        {
            STATE.with(|s| {
                if let Ok(mut s) = s.try_borrow_mut() {
                    let by = if matches!(m, 0x201 | 0x203 | 0x204 | 0x207) {
                        s.live
                            .as_ref()
                            .filter(|g| g.clock.hwnd == h)
                            .and_then(|g| g.bitmap.as_ref())
                            .map_or(0, |p| p.click_delta(y(l)))
                    } else {
                        0
                    };
                    s.stop(h);
                    if by != 0 {
                        send(h, EM_LINESCROLL, 0, by as isize);
                    }
                }
            });
            false
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../tests/scroll_pixels.rs"]
mod pixels;
