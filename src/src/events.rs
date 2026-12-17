//! Win32 message dispatch. While a modal common dialog is open the main owner
//! is disabled. Re-entrant edit notifications are posted for the main loop.
#[path = "smooth.rs"]
mod smooth;
use crate::{
    app::{App, APP},
    popup::{self, Cmd},
    ui::{self, Hit},
    win::*,
};
use std::{
    ffi::OsString, mem::zeroed, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null_mut,
};
#[link(name = "comctl32")]
extern "system" {
    fn SetWindowSubclass(
        h: H,
        p: unsafe extern "system" fn(H, u32, usize, isize, usize, usize) -> isize,
        id: usize,
        data: usize,
    ) -> i32;
    fn DefSubclassProc(h: H, m: u32, w: usize, l: isize) -> isize;
}
thread_local! {static COMPOSING:std::cell::Cell<H>=const{std::cell::Cell::new(NIL)};}
pub fn composing(h: H) -> bool {
    !h.is_null() && COMPOSING.get() == h
}
pub fn hook_editor(h: H, owner: H) {
    unsafe {
        SetWindowSubclass(h, editor_proc, 42, owner as usize);
    }
}
unsafe extern "system" fn editor_proc(
    h: H,
    m: u32,
    w: usize,
    l: isize,
    _id: usize,
    owner: usize,
) -> isize {
    // A restyle changes selection and could terminate an in-progress IME conversion.
    if m == 0x10d {
        COMPOSING.set(h);
    }
    if matches!(m, 0x10e | 0x82) && composing(h) {
        COMPOSING.set(NIL);
        if m == 0x10e && crate::rich::is_formatted(h) {
            SetTimer(owner as H, 5, 90, NIL);
        }
    }
    if smooth::filter(h, m, w, l) {
        return 0;
    }
    if m == 0x302 && crate::rich::is_rich(h) {
        crate::rich::paste(h);
        return 0;
    }
    if m == WM_CONTEXTMENU {
        post(owner as _, WM_CONTEXTMENU, h as _, l);
        return 0;
    }
    if m == WM_MOUSEWHEEL && w & 8 != 0 {
        post(owner as _, m, w, l);
        return 0;
    }
    if m == WM_KEYDOWN && w == 9 {
        return 0;
    }
    let result = DefSubclassProc(h, m, w, l);
    if matches!(m, WM_PAINT | 0x317 | 0x318) {
        crate::proofing::paint(h, w as _);
    }
    result
}
pub fn pretranslate(m: &Msg) -> bool {
    if matches!(m.id, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // Let Alt+F/E/V replace an open menu through the normal accelerator path.
        if popup::is_open() && matches!(m.w, 70 | 69 | 86) && down(0x12) && !down(0x11) {
            popup::close();
        } else if popup::key(m.w) {
            return true;
        }
        return APP.with(|p| {
            p.try_borrow_mut()
                .ok()
                .and_then(|mut app| app.as_mut().map(|a| a.key(m)))
                .unwrap_or(false)
        });
    }
    false
}
pub fn after(m: &Msg) {
    if !matches!(
        m.id,
        0x101 | WM_LBUTTONUP | 0x102 | WM_MOUSEMOVE | 0x114 | 0x115
    ) {
        return;
    }
    if m.id == WM_MOUSEMOVE && m.w & 1 == 0 {
        return;
    }
    APP.with(|p| {
        if let Ok(mut state) = p.try_borrow_mut() {
            if let Some(a) = state.as_mut() {
                if m.hwnd == a.edit() {
                    a.status()
                }
            }
        }
    })
}
impl App {
    fn repaint_hit(&self, item: Hit) {
        if item == Hit::None {
            return;
        }
        let r = self.layout.rect(item);
        if self.searching && self.layout.panel.contains(r.left, r.top) {
            redraw(self.panel)
        }
        dirty(self.h, r);
    }
    fn hover(&mut self, hit: Hit) {
        if self.hot == hit {
            return;
        }
        let previous = std::mem::replace(&mut self.hot, hit);
        // Always invalidate BOTH buttons, also when crossing client/NC boundaries.
        self.repaint_hit(previous);
        self.repaint_hit(hit);
        if hit == Hit::Settings {
            self.motion(1, 0)
        }
    }
    fn cancel_press(&mut self) {
        let previous = std::mem::take(&mut self.pushed);
        self.drag_at = None;
        self.dragged = false;
        self.repaint_hit(previous);
    }
    fn reset_pointer(&mut self) {
        self.hover(Hit::None);
        self.cancel_press();
    }
    fn pointer(&mut self, h: H, m: u32, l: isize) {
        if self.keyboard != Hit::None && matches!(m, WM_LBUTTONDOWN | WM_MOUSEMOVE) {
            self.keyboard = Hit::None;
            redraw(self.h);
        }
        let mut x = x(l);
        let mut y = y(l);
        if h == self.panel {
            x += self.layout.panel.left;
            y += self.layout.panel.top
        }
        let hit = if m == WM_MOUSELEAVE {
            Hit::None
        } else {
            self.layout.hit(x, y)
        };
        // A client-leave notification may arrive after a non-client move.
        // The maximize button lives in HTMAXBUTTON so Windows can show Snap Layouts.
        if m != WM_MOUSELEAVE || self.hot != Hit::Maximize {
            self.hover(hit);
        }
        match m {
            WM_MOUSEMOVE => {
                if unsafe { GetCapture() } != h {
                    track(h)
                }
                if self.pushed == Hit::SettingsScroll {
                    if let Some(start) = self.drag_at {
                        let vh = (self.layout.height
                            - self.layout.title.bottom
                            - 2 * px(4, self.dpi)
                            - self.layout.rect(Hit::SettingsScroll).height())
                        .max(1);
                        let delta = (y - start.y) * self.layout.settings_max_scroll / vh;
                        self.settings_scroll = (self.settings_scroll + delta)
                            .clamp(0, self.layout.settings_max_scroll);
                        self.drag_at = Some(Point { x, y });
                        self.reflow();
                    }
                }
                if let Hit::Tab(from) = self.pushed {
                    if let Some(pt) = self.drag_at {
                        if (x - pt.x).abs() > px(10, self.dpi) {
                            if let Hit::Tab(to) | Hit::TabClose(to) = hit {
                                if from != to && from < self.pages.len() && to < self.pages.len() {
                                    let target = self.layout.rect(Hit::Tab(to));
                                    let half = target.left + target.width() / 2;
                                    if to > from && x < half || to < from && x > half {
                                        return;
                                    }
                                    let page = self.pages.remove(from);
                                    self.pages.insert(to, page);
                                    let t = self.docs.tabs.remove(from);
                                    self.docs.tabs.insert(to, t);
                                    self.docs.active = to;
                                    self.dragged = true;
                                    self.pushed = Hit::Tab(to);
                                    self.drag_at = Some(Point { x, y });
                                    self.reflow();
                                    self.schedule()
                                }
                            }
                        }
                    }
                }
            }
            WM_LBUTTONDOWN => {
                if popup::is_heading(hit) {
                    self.reset_pointer();
                    self.click(hit);
                    return;
                }
                self.pushed = hit;
                self.drag_at = Some(Point { x, y });
                self.dragged = false;
                if let Hit::Tab(j) = hit {
                    if j != self.active() || self.settings {
                        self.switch(j);
                        self.hot = hit
                    }
                }
                unsafe {
                    SetCapture(h);
                }
                dirty(self.h, self.layout.rect(hit));
                if h == self.panel {
                    redraw(h)
                }
            }
            WM_LBUTTONUP => {
                let pressed = self.pushed;
                self.pushed = Hit::None;
                self.drag_at = None;
                unsafe {
                    if GetCapture() == h {
                        ReleaseCapture();
                    }
                }
                dirty(self.h, self.layout.rect(pressed));
                if h == self.panel {
                    redraw(h)
                }
                if pressed == hit && !self.dragged && !matches!(hit, Hit::Tab(_)) {
                    self.click(hit)
                } else if matches!(pressed, Hit::Tab(_)) {
                    focus(self.edit())
                }
            }
            WM_MBUTTONUP => {
                if let Hit::Tab(j) | Hit::TabClose(j) = hit {
                    self.close_tab(j)
                }
            }
            _ => {}
        }
    }
    fn scroll(&mut self, w: usize, l: isize) {
        let delta = (w >> 16) as i16 as i32;
        if delta == 0 {
            return;
        }
        if self.settings {
            self.keyboard = Hit::None;
            let d = delta * px(84, self.dpi) / 120;
            self.settings_scroll =
                (self.settings_scroll - d).clamp(0, self.layout.settings_max_scroll);
            self.reflow();
            return;
        }
        if w & 8 != 0 {
            self.command(if delta > 0 { Cmd::ZoomIn } else { Cmd::ZoomOut });
            return;
        }
        let mut p = Point { x: x(l), y: y(l) };
        unsafe {
            ScreenToClient(self.h, &mut p);
        }
        if self.layout.title.contains(p.x, p.y) {
            self.step_tab(if delta > 0 { -1 } else { 1 })
        }
    }
    fn nc_hit(&self, l: isize) -> isize {
        let mut p = Point { x: x(l), y: y(l) };
        unsafe {
            ScreenToClient(self.h, &mut p);
        }
        let x = p.x;
        let y = p.y;
        let r = client(self.h);
        let b = px(6, self.dpi);
        if unsafe { IsZoomed(self.h) } == 0 {
            if y < b {
                return if x < b {
                    13
                } else if x >= r.r - b {
                    14
                } else {
                    12
                };
            }
            if y >= r.b - b {
                return if x < b {
                    16
                } else if x >= r.r - b {
                    17
                } else {
                    15
                };
            }
            if x < b {
                return 10;
            }
            if x >= r.r - b {
                return 11;
            }
        }
        match self.layout.hit(x, y) {
            Hit::Drag => 2,
            Hit::Maximize => 9,
            Hit::None if y < self.layout.title.bottom => 2,
            _ => 1,
        }
    }
    unsafe fn drop_files(&mut self, drop: H) {
        let count = drag_file(drop, u32::MAX, null_mut(), 0);
        if count > 128 {
            drag_finish(drop);
            self.open_queue_full();
            return;
        }
        let mut files = Vec::with_capacity(count as usize);
        for i in 0..count {
            let n = drag_file(drop, i, null_mut(), 0);
            if n == 0 || n > 32767 {
                continue;
            }
            let mut path = vec![0; n as usize + 1];
            if drag_file(drop, i, path.as_mut_ptr(), n + 1) == n {
                files.push(OsString::from_wide(&path[..n as usize]).into());
            }
        }
        drag_finish(drop);
        self.open_paths_from_ui(files);
    }
    unsafe fn receive(&mut self, l: isize) -> isize {
        if l == 0 || self.closing {
            return 0;
        }
        let b = &*(l as *const CopyData);
        if b.id != 0x52544e50
            || b.data.is_null()
            || b.bytes < 2
            || b.bytes % 2 != 0
            || b.bytes > 1048576
        {
            return 0;
        }
        let raw = std::slice::from_raw_parts(b.data.cast::<u16>(), (b.bytes / 2) as _);
        if raw.last() != Some(&0) {
            return 0;
        }
        let mut files = Vec::new();
        for path in raw.split(|&n| n == 0).filter(|v| !v.is_empty()) {
            let p = PathBuf::from(OsString::from_wide(path));
            if files.len() >= 128 || !p.is_absolute() || p.to_string_lossy().starts_with(r"\\") {
                return 0;
            }
            files.push(p);
        }
        self.enqueue_open(files) as isize
    }
    unsafe fn draw(&self, h: H, output: H) {
        let mut ps: Paint = zeroed();
        let dc = if output.is_null() {
            BeginPaint(h, &mut ps)
        } else {
            output
        };
        if !dc.is_null() {
            self.view(|v| {
                if h == self.panel {
                    ui::paint_panel(dc, &self.layout, v)
                } else {
                    if output.is_null() {
                        ui::paint(dc, &self.layout, v)
                    } else {
                        let print = ui::View { mica: false, ..*v };
                        ui::paint(dc, &self.layout, &print)
                    }
                }
            })
        }
        if output.is_null() {
            EndPaint(h, &ps);
        }
    }
}

// EDIT can paint synchronously inside a common dialog or DialogBox while
// dispatch still owns &mut App. Returning DefWindowProc there uses white
// COLOR_WINDOW in a dark editor. Publish the small paint-only state before
// any message is dispatched; this neither borrows App nor allocates on paint.
#[derive(Clone, Copy)]
struct ControlPaint {
    owner: H,
    // Brushes are owned by App and unpublished before they are retired.
    document: (H, u32),
    input: (H, u32),
    foreground: u32,
}
thread_local! {
    static CONTROL_PAINT: std::cell::Cell<Option<ControlPaint>> = const {std::cell::Cell::new(None)};
}
pub(crate) fn publish_control_paint(a: &App) {
    CONTROL_PAINT.set(Some(ControlPaint {
        owner: a.h,
        document: (a.bg, a.edit_color),
        input: (a.input_bg, a.input_color),
        foreground: a.fg,
    }));
}
pub(crate) fn remove_control_paint(owner: H) {
    let _ = CONTROL_PAINT.try_with(|c| {
        if c.get().is_some_and(|p| p.owner == owner) {
            c.set(None);
        }
    });
}
unsafe fn control_paint(h: H, w: usize, panel: bool) -> Option<isize> {
    let p = CONTROL_PAINT.get()?;
    if (if panel { GetParent(h) } else { h }) != p.owner {
        return None;
    }
    let (brush, background) = if panel { p.input } else { p.document };
    if brush.is_null() {
        return None;
    }
    SetTextColor(w as H, p.foreground);
    SetBkColor(w as H, background);
    Some(brush as _)
}

unsafe fn dispatch(h: H, m: u32, w: usize, l: isize, panel: bool) -> isize {
    if m == WM_ERASEBKGND {
        return 1;
    }
    if matches!(m, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC) {
        return control_paint(h, w, panel).unwrap_or_else(|| DefWindowProcW(h, m, w, l));
    }
    if !panel {
        match m {
            WM_NCCALCSIZE => {
                if w != 0 && l != 0 && IsZoomed(h) != 0 {
                    let r = &mut *(l as *mut Rc);
                    let dpi = GetDpiForWindow(h).max(96);
                    let border = GetSystemMetricsForDpi(92, dpi);
                    let x = GetSystemMetricsForDpi(32, dpi) + border;
                    let y = GetSystemMetricsForDpi(33, dpi) + border;
                    r.l += x;
                    r.r -= x;
                    r.t += y;
                    r.b -= y;
                }
                return 0;
            }
            WM_GETMINMAXINFO if l != 0 => {
                let m = &mut *(l as *mut MinMax);
                let dpi = GetDpiForWindow(h).max(96);
                m.min_track = Point {
                    x: px(320, dpi),
                    y: px(220, dpi),
                };
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            0x86 => return DefWindowProcW(h, m, w, -1),
            WM_COMMAND if w >> 16 == EN_CHANGE => {
                post(h, WM_EDITED, 0, l);
                return 0;
            }
            _ => {}
        }
    } else if m == WM_COMMAND {
        redraw(h);
        return 0;
    }
    let result = APP.with(|state| {
        let Ok(mut guard) = state.try_borrow_mut() else {
            if (m == WM_SIZE || m == 0x02e0) && !panel {
                post(h, WM_LAYOUT, 0, 0);
            }
            if (m == WM_CLOSE || m == 0x11) && !panel {
                return Some(0);
            }
            return None;
        };
        let a = guard.as_mut()?;
        if panel && a.panel != h || !panel && a.h != h {
            return None;
        }
        match m {
            WM_PAINT => a.draw(h, NIL),
            0x318 if w != 0 => a.draw(h, w as H),

            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE | WM_MBUTTONUP => {
                a.pointer(h, m, l)
            }
            0x215 | 0x1f => {
                a.reset_pointer();
                return None;
            }
            _ if panel => return None,
            WM_NCHITTEST => return Some(a.nc_hit(l)),
            0xa0 => {
                // Crossing from the close button to the caption or a resize
                // border is also a leave, even if no WM_MOUSELEAVE arrives.
                if w == 9 {
                    a.hover(Hit::Maximize);
                    let mut t = Track {
                        size: std::mem::size_of::<Track>() as _,
                        flags: 18, // TME_LEAVE | TME_NONCLIENT
                        hwnd: h,
                        time: 0,
                    };
                    TrackMouseEvent(&mut t);
                } else {
                    a.hover(Hit::None);
                }
                return None;
            }
            0x2a2 => {
                if a.hot == Hit::Maximize {
                    a.hover(Hit::None);
                }
                return None;
            }
            0xa1 if w == 9 => {
                a.hover(Hit::Maximize);
                a.pushed = Hit::Maximize;
                a.dragged = false;
                SetCapture(h);
                a.repaint_hit(Hit::Maximize);
            }
            0xa2 if a.pushed == Hit::Maximize => {
                a.cancel_press();
                if GetCapture() == h {
                    ReleaseCapture();
                }
                if w == 9 {
                    a.click(Hit::Maximize)
                } else {
                    a.hover(Hit::None);
                }
            }
            0xa5 if w == 2 => native_menu(h, Point { x: x(l), y: y(l) }),
            3 => {
                // WM_MOVE: dismiss a detached flyout.
                if popup::heading(h).is_some() {
                    popup::close()
                }
                return None;
            }
            WM_SIZE | WM_LAYOUT | WM_FRAME_READY => {
                if m == WM_SIZE && popup::heading(h).is_some() {
                    popup::close()
                }
                if m == WM_FRAME_READY {
                    a.frame_margins = (-1, -1);
                }
                if m == WM_SIZE || m == WM_FRAME_READY {
                    a.reset_pointer();
                }
                if IsIconic(h) == 0 {
                    a.reflow();
                    a.status();
                }
            }
            0x02e0 => {
                if popup::heading(h).is_some() {
                    popup::close()
                }
                a.dpi = (w & 0xffff) as _;
                a.frame_margins = (-1, -1);
                a.set_fonts();
                if l != 0 {
                    let r = *(l as *const Rc);
                    SetWindowPos(h, NIL, r.l, r.t, r.w(), r.h(), 0x14);
                }
                a.reflow();
                a.status();
            }
            0x31a | 0x1a | 0x31e => {
                a.set_theme();
                a.reflow();
            }
            6 => {
                a.focused = w & 0xffff != 0;
                if !a.focused {
                    a.reset_pointer();
                    popup::close();
                }
                dirty(h, a.layout.title);
                return None;
            }
            WM_SETFOCUS => {
                if !a.settings {
                    focus(a.edit())
                }
            }
            WM_COMMAND => match w & 0xffff {
                40001 => a.new_tab(false),
                40002 => a.step_tab(1),
                40003 => a.step_tab(-1),
                40004 => {
                    let i = a.active();
                    a.save(i, false);
                }
                40005 => a.command(Cmd::Find),
                40006 => a.command(Cmd::Replace),
                40007 => a.command(Cmd::Settings),
                40008 => a.command(Cmd::Wrap),
                40009 => a.command(Cmd::Status),
                40010 => a.command(Cmd::CloseTab),
                40011 => a.menu(Hit::File, None),
                40012 => a.menu(Hit::Edit, None),
                40013 => a.menu(Hit::View, None),
                40014 => a.find_next(false),
                40015 => a.replace_match(true),
                40016 => a.close_find(),
                40017 => a.command(Cmd::ZoomIn),
                40018 => a.command(Cmd::ZoomReset),
                40019 => a.command(Cmd::Theme(1)),
                40020 => a.command(Cmd::Theme(2)),
                40021 => a.toggle_formatted(),
                40022 => a.command(Cmd::Bold),
                40023 => a.command(Cmd::Italic),
                40024 => a.command(Cmd::Strike),
                40025 => a.click(Hit::SpellSetting),
                _ => {}
            },
            WM_ACTION => {
                if let Some(c) = popup::take() {
                    a.command(c)
                }
            }
            WM_EDITED => a.changed(l as H),
            WM_REFRESH => a.status(),
            WM_OPEN_READY => a.poll_open(),
            WM_TIMER => match w {
                1 => {
                    a.checkpoint(false);
                }
                2 => a.animate(),
                4 => a.poll_updates(),
                6 => a.proof_start(),
                7 => a.proof_poll(),
                8 => a.poll_open(),
                9 => a.poll_checkpoint(),
                5 => {
                    KillTimer(h, 5);
                    let editor = a.edit();
                    a.style_control(editor);
                    a.reflect_style(editor);
                }
                3 => {
                    KillTimer(h, 3);
                    a.flash = None;
                    dirty(h, a.layout.status)
                }
                _ => {}
            },
            WM_DROPFILES => a.drop_files(w as H),
            WM_MOUSEWHEEL => a.scroll(w, l),
            WM_CONTEXTMENU => a.context(w as H, l),
            WM_COPYDATA => return Some(a.receive(l)),
            WM_CLOSE => {
                a.close();
            }
            0x11 => {
                if !a.prefs.restore {
                    for i in 0..a.pages.len() {
                        if !a.confirm(i) {
                            return Some(0);
                        }
                    }
                }
                return Some(a.checkpoint(true) as isize);
            }
            0x16 if w != 0 => {
                a.closing = true;
                DestroyWindow(h);
            }
            _ => return None,
        }
        Some(0)
    });
    result.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
pub unsafe extern "system" fn proc(h: H, m: u32, w: usize, l: isize) -> isize {
    dispatch(h, m, w, l, false)
}
pub unsafe extern "system" fn panel_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    dispatch(h, m, w, l, true)
}
