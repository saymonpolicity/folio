use crate::{
    dialogs::Printer,
    popup,
    settings::Prefs,
    storage::{self, Session, SessionStore, SessionWriter, Tab},
    ui::{self, Hit, Layout, Rect, TabView, View},
    win::*,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    time::Instant,
};
thread_local! {pub static APP: RefCell<Option<App>> =const{RefCell::new(None)};}
#[derive(Default)]
pub struct Page {
    pub h: H,
    pub md: bool,
    pub stale: bool,
    pub title: String,
}
#[derive(Default)]
pub struct Motion {
    pub start: Option<Instant>,
    pub gear: bool,
    pub find: bool,
    pub settings: bool,
    pub delta: i32,
    pub t: f64,
}
pub struct App {
    pub h: H,
    pub panel: H,
    pub find: H,
    pub sub: H,
    pub prefs: Prefs,
    pub dir: PathBuf,
    pub store: SessionWriter,
    pub checkpoint_queued: bool,
    pub primary: bool,
    pub docs: Session,
    pub pages: Vec<Page>,
    pub layout: Layout,
    pub dpi: u32,
    pub ru: bool,
    pub dark: bool,
    pub mica: bool,
    pub focused: bool,
    pub font: H,
    pub ui_font: H,
    pub bg: H,
    pub input_bg: H,
    pub fg: u32,
    pub edit_color: u32,
    pub input_color: u32,
    pub printer: Printer,
    pub hot: Hit,
    pub keyboard: Hit,
    pub pushed: Hit,
    pub settings: bool,
    pub settings_scroll: i32,
    pub searching: bool,
    pub replacing: bool,
    pub status_pos: String,
    pub status_chars: String,
    pub format_active: u32,
    pub motion: Motion,
    pub first_tab: usize,
    pub drag_at: Option<Point>,
    pub dragged: bool,
    pub closing: bool,
    pub opening: storage::opening::OpenQueue,
    pub open_hint: bool,
    pub background_error: bool,
    pub scheduled: bool,
    pub last_sel: (u32, u32),
    pub last_size: i32,
    pub flash: Option<String>,
    pub frame_margins: (i32, i32),
}
impl Drop for App {
    fn drop(&mut self) {
        crate::events::remove_control_paint(self.h);
        unsafe {
            for o in [self.font, self.ui_font, self.bg, self.input_bg] {
                if !o.is_null() {
                    DeleteObject(o);
                }
            }
        }
    }
}
#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, data: H, flags: u32) -> i32;
}
pub fn supports_motion() -> bool {
    let mut v = 1i32;
    unsafe { SystemParametersInfoW(0x1042, 0, &mut v as *mut _ as _, 0) };
    v != 0
}
pub fn is_md(p: &Path) -> bool {
    p.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}
pub fn title(tab: &Tab, ru: bool) -> String {
    if let Some(name) = tab.path.as_deref().and_then(|p| p.file_name()) {
        return name.to_string_lossy().to_string();
    }
    let s = tab.text.lines().next().unwrap_or("").trim();
    if !s.is_empty() {
        s.chars().take(48).collect()
    } else if ru {
        "Без имени".to_owned()
    } else {
        "Untitled".to_owned()
    }
}
pub fn chars_label(n: usize, sel: usize, ru: bool) -> String {
    let word = if ru {
        if (11..=14).contains(&(n % 100)) {
            "символов"
        } else {
            match n % 10 {
                1 => "символ",
                2..=4 => "символа",
                _ => "символов",
            }
        }
    } else if n == 1 {
        "character"
    } else {
        "characters"
    };
    if sel > 0 {
        format!("{sel} {} {n} {word}", if ru { "из" } else { "of" })
    } else {
        format!("{n} {word}")
    }
}
impl App {
    pub fn new(
        dir: PathBuf,
        store: SessionStore,
        docs: Session,
        prefs: Prefs,
        primary: bool,
    ) -> Self {
        let ru = crate::locale::russian();
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        Self {
            h: NIL,
            panel: NIL,
            find: NIL,
            sub: NIL,
            dir,
            store: SessionWriter::new(store),
            checkpoint_queued: false,
            primary,
            prefs,
            docs,
            pages: vec![],
            layout: Layout::default(),
            dpi,
            ru,
            dark: false,
            mica: false,
            focused: true,
            font: NIL,
            ui_font: NIL,
            bg: NIL,
            input_bg: NIL,
            fg: 0,
            edit_color: 0,
            input_color: 0,
            printer: Printer::default(),
            hot: Hit::None,
            keyboard: Hit::None,
            pushed: Hit::None,
            settings: false,
            settings_scroll: 0,
            searching: false,
            replacing: false,
            status_pos: String::new(),
            status_chars: String::new(),
            format_active: 0,
            motion: Motion {
                t: 1.,
                ..Default::default()
            },
            first_tab: 0,
            drag_at: None,
            dragged: false,
            closing: false,
            opening: Default::default(),
            open_hint: false,
            background_error: false,
            scheduled: false,
            last_sel: (u32::MAX, 0),
            last_size: -1,
            flash: None,
            frame_margins: (-1, -1),
        }
    }
    pub fn initial_bounds(&self) -> Rc {
        if let Some([xx, yy, w, h]) = self.prefs.window {
            let m = monitor(Point {
                x: xx + w / 2,
                y: yy + h / 2,
            });
            if xx + 100 < m.r && xx + w - 100 > m.l && yy >= m.t - 12 && yy < m.b - 48 {
                let delta = if self.primary { 0 } else { 24 };
                let l = (xx + delta).min(m.r - 150);
                let t = (yy + delta).min(m.b - 90);
                return Rc {
                    l,
                    t,
                    r: l + w,
                    b: t + h,
                };
            }
        }
        let mut p = Point::default();
        unsafe {
            GetCursorPos(&mut p);
        }
        let m = monitor(p);
        let w = px(962, self.dpi).min((m.w() * 4 / 5).max(400));
        let h = px(638, self.dpi).min((m.h() * 4 / 5).max(270));
        let l = m.l + (m.w() - w) / 2;
        let t = m.t + (m.h() - h) / 2;
        Rc {
            l,
            t,
            r: l + w,
            b: t + h,
        }
    }
    pub fn tr(&self, ru: &'static str, en: &'static str) -> &'static str {
        if self.ru {
            ru
        } else {
            en
        }
    }
    pub fn active(&self) -> usize {
        self.docs.active
    }
    pub fn edit(&self) -> H {
        self.pages.get(self.active()).map_or(NIL, |p| p.h)
    }
    pub fn expire_status(&mut self) {
        self.last_sel = (u32::MAX, 0);
        self.last_size = -1;
        if self.prefs.spelling {
            self.proof_changed()
        }
    }
    pub fn start(&mut self) -> bool {
        for t in &self.docs.tabs {
            self.pages.push(Page {
                title: title(t, self.ru),
                md: t.markdown != 0 || t.path.as_deref().is_some_and(is_md),
                ..Page::default()
            })
        }
        if self.docs.tabs.is_empty() {
            self.push(Tab::default(), false);
        }
        self.docs.active = self.docs.active.min(self.pages.len() - 1);
        self.set_theme();
        self.set_fonts();
        let i = self.active();
        if !self.load_editor(i) {
            return false;
        }

        self.reflow();
        self.status();
        self.caption();
        if self.prefs.spelling {
            self.proof_changed()
        }
        true
    }
    pub fn push(&mut self, t: Tab, md: bool) {
        self.pages.push(Page {
            title: title(&t, self.ru),
            md,
            ..Page::default()
        });
        self.docs.tabs.push(t);
    }
    pub fn caption(&self) {
        let i = self.active();
        if i < self.pages.len() {
            let prefix = if self.docs.tabs[i].dirty { "*" } else { "" };
            let name = if self.settings {
                self.tr("Параметры", "Settings")
            } else {
                &self.pages[i].title
            };
            set_text(self.h, &format!("{prefix}{name} — folio"));
        }
    }
    pub fn set_theme(&mut self) {
        unsafe {
            let dark = match self.prefs.theme {
                1 => false,
                2 => true,
                _ => system_dark(),
            };
            self.dark = dark;
            let (bg, fg, input) = ui::palette(dark);
            self.edit_color = bg;
            self.fg = fg;
            self.input_color = input;
            let b = CreateSolidBrush(bg);
            let i = CreateSolidBrush(input);
            let old = [
                std::mem::replace(&mut self.bg, b),
                std::mem::replace(&mut self.input_bg, i),
            ];
            crate::events::publish_control_paint(self);
            for obj in old {
                if !obj.is_null() {
                    DeleteObject(obj);
                }
            }
            dwm(self.h, 20, dark as _);
            dwm(self.h, 33, 2);
            self.mica = dwm(self.h, 38, 4) || dwm(self.h, 38, 2);
            self.frame_margins = (-1, -1);
            for h in self.pages.iter().map(|p| p.h).chain([self.find, self.sub]) {
                if !h.is_null() {
                    dark_control(h, dark);
                    self.style_control(h);
                    redraw(h)
                }
            }
            redraw(self.h);
            redraw(self.panel)
        }
    }
    pub fn font_info(&self, zoomed: bool) -> LogFont {
        let z = if zoomed { self.prefs.zoom } else { 100 };
        let px = ((self.prefs.size as i64 * self.dpi as i64 * z as i64 + 3600) / 7200)
            .clamp(2, 1800) as i32;
        log_font(&self.prefs.face, px, self.prefs.bold, self.prefs.italic)
    }
    pub fn set_fonts(&mut self) {
        unsafe {
            let f = CreateFontIndirectW(&self.font_info(true));
            let t = CreateFontIndirectW(&log_font(
                "Segoe UI Variable Text",
                px(14, self.dpi),
                false,
                false,
            ));
            if f.is_null() || t.is_null() {
                if !f.is_null() {
                    DeleteObject(f);
                }
                if !t.is_null() {
                    DeleteObject(t);
                }
                return;
            }
            for p in &self.pages {
                if !p.h.is_null() {
                    if crate::rich::is_rich(p.h) {
                        self.style_control(p.h)
                    } else {
                        send(p.h, WM_SETFONT, f as _, 0);
                    }
                    self.margins(p.h);
                    redraw(p.h)
                }
            }
            for h in [self.find, self.sub] {
                if !h.is_null() {
                    send(h, WM_SETFONT, t as _, 1);
                }
            }
            for old in [
                std::mem::replace(&mut self.font, f),
                std::mem::replace(&mut self.ui_font, t),
            ] {
                if !old.is_null() {
                    DeleteObject(old);
                }
            }
            self.expire_status();
        }
    }
    pub fn margins(&self, h: H) {
        let gap = px(16, self.dpi) as isize;
        let both = gap | (gap << 16);
        if send(h, EM_GETMARGINS, 0, 0) != both {
            send(h, EM_SETMARGINS, 3, both);
        }
    }
    pub fn load_editor(&mut self, i: usize) -> bool {
        self.load_prepared_editor(i, None)
    }
    fn load_prepared_editor(&mut self, i: usize, prepared: Option<&[u16]>) -> bool {
        if !self.pages[i].h.is_null() {
            return true;
        }
        let style = WS_CHILD
            | 0x04000000
            | 0x10000
            | 0x00200000
            | 0x0004
            | 0x40
            | 0x100
            | 0x1000
            | if self.prefs.wrap {
                0
            } else {
                0x00100000 | 0x80
            };
        let Some(edit) = self.editor_control(i, style, prepared) else {
            return false;
        };
        let t = &self.docs.tabs[i];
        send(edit, EM_SETMODIFY, 0, 0);
        self.pages[i].h = edit;
        if i == self.active() {
            self.place_editor(edit);
        }
        let selected = if crate::rich::is_rich(edit) && t.selection == (0, 0) {
            crate::rich::native_selection(edit) != (0, 0)
        } else {
            selection(edit) != t.selection
        };
        if selected {
            select(edit, t.selection.0, t.selection.1);
        }
        // Fresh plain controls already start at the first line. Don't ask
        // native EDIT to lay out its lines to confirm the opening position.
        if selected || t.first_line != 0 {
            let line = send(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let delta = t.first_line as isize - line;
            if delta != 0 {
                send(edit, EM_LINESCROLL, 0, delta);
            }
        }
        true
    }
    pub fn editor_rect(&self) -> Option<Rect> {
        let pad = px(6, self.dpi);
        let mut r = self.layout.editor;
        if r.width() <= 0 || r.height() <= pad {
            // Before the first layout, or when the Settings page is open,
            // ask the same document layout code for the actual viewport.
            let client = client(self.h);
            r = self.view(|v| {
                let v = View {
                    settings: false,
                    ..*v
                };
                ui::layout(client.w(), client.h(), self.dpi, &v).editor
            });
        }
        if r.width() < 1 || r.height() <= pad {
            return None;
        }
        r.top += pad;
        Some(r)
    }
    pub fn place_editor(&self, h: H) {
        if let Some(r) = self.editor_rect() {
            let cur = window(h);
            let mut origin = Point::default();
            let mapped = unsafe { ClientToScreen(self.h, &mut origin) } != 0;
            if !mapped
                || (cur.l - origin.x, cur.t - origin.y, cur.w(), cur.h())
                    != (r.left, r.top, r.width(), r.height())
            {
                place(h, r);
            }
            self.margins(h);
        }
    }
    pub fn view<'a, T>(&'a self, func: impl FnOnce(&View<'_>) -> T) -> T {
        let idx = self.active();
        let tabs = self
            .pages
            .iter()
            .zip(&self.docs.tabs)
            .map(|(p, t)| TabView {
                title: &p.title,
                dirty: t.dirty,
            })
            .collect::<Vec<_>>();
        let p = &self.prefs;
        let font = format!("{}, {}{}", p.face, p.size, self.tr(" пт", " pt"));
        let t = self.docs.tabs.get(idx);
        let md = t.is_some_and(|tab| tab.markdown == 1);
        let x = 1.0 - self.motion.t;
        let focus = unsafe { GetFocus() };
        let v = View {
            tabs: &tabs,
            active: idx,
            first_tab: self.first_tab,
            hot: if self.settings && self.keyboard != Hit::None {
                self.keyboard
            } else {
                popup::heading(self.h).unwrap_or(self.hot)
            },
            keyboard: self.keyboard,
            pushed: self.pushed,
            dark: self.dark,
            ru: self.ru,
            maximized: unsafe { IsZoomed(self.h) != 0 },
            mica: self.mica,
            native_caption: crate::frame::native(self.h),
            caption_inset: crate::frame::inset(self.h),
            caption_top: crate::frame::top_inset(self.h),
            focused: self.focused,
            settings: self.settings,
            show_status: p.status,
            status_pos: &self.status_pos,
            status_chars: if self.open_hint {
                self.tr("Открытие… Esc для отмены", "Opening… Esc to cancel")
            } else {
                self.flash.as_deref().unwrap_or(&self.status_chars)
            },
            status_format: if crate::rich::is_formatted(self.edit()) {
                self.tr("Форматированный", "Formatted")
            } else if md {
                self.tr("Синтаксис Markdown", "Markdown syntax")
            } else {
                self.tr("Обычный текст", "Plain text")
            },
            zoom: p.zoom,
            eol: t.map_or("Windows (CRLF)", |t| t.eol.label()),
            encoding: t.map_or("UTF-8", |t| t.encoding.ui_label(self.ru)),
            show_find: self.searching,
            show_replace: self.replacing,
            find_focus: focus == self.find,
            replace_focus: focus == self.sub,
            wrap: p.wrap,
            formatting: p.formatting,
            markdown: crate::rich::is_formatted(self.edit()),
            format_active: self.format_active,
            theme: p.theme,
            font: &font,
            open_tab: p.tabs,
            session: p.restore,
            recent: p.recent,
            spelling: p.spelling,
            settings_scroll: self.settings_scroll,
            settings_shift: if self.motion.settings {
                -(px(50, self.dpi) as f64 * x) as i32
            } else {
                0
            },
            find_shift: if self.motion.find {
                -(px(12, self.dpi) as f64 * x) as i32
            } else {
                0
            },
            gear_turn: if self.motion.gear {
                (self.motion.t * 255.) as u8
            } else {
                0
            },
            tab_offset: (self.motion.delta as f64 * x).round() as i32,
            ..View::default()
        };
        func(&v)
    }
    pub fn reflow(&mut self) {
        let rc = client(self.h);
        if rc.w() <= 0 || rc.h() <= 0 {
            return;
        }
        let l = self.view(|v| ui::layout(rc.w(), rc.h(), self.dpi, v));
        self.first_tab = l.first_tab;
        self.settings_scroll = self.settings_scroll.min(l.settings_max_scroll);
        let old_panel = self.layout.panel;
        let old_editor = self.layout.editor;
        self.layout = l;
        let plain_frame = if crate::frame::native(self.h) {
            (self.layout.title.bottom, 0)
        } else {
            (0, 0)
        };
        let margins = match (self.mica, self.settings) {
            (true, true) => (-1, 0), // Only Settings shares the full system backdrop.
            (true, false) => (self.layout.menu.bottom, self.layout.status.height().max(0)),
            (false, _) => plain_frame,
        };
        if self.frame_margins != margins {
            self.frame_margins = margins;
            if !extend(self.h, margins.0, margins.1) && self.mica {
                self.mica = false;
                self.frame_margins = plain_frame;
                let _ = extend(self.h, plain_frame.0, plain_frame.1);
            }
        }
        let edit = self.edit();
        if !edit.is_null() {
            if !self.settings
                && (old_editor != self.layout.editor || unsafe { IsWindowVisible(edit) } == 0)
            {
                self.place_editor(edit);
            }
            show(edit, !self.settings)
        }
        if self.searching && !self.settings && !self.panel.is_null() {
            let p = self.layout.panel;
            if old_panel != p || unsafe { IsWindowVisible(self.panel) } == 0 {
                unsafe {
                    SetWindowPos(self.panel, NIL, p.left, p.top, p.width(), p.height(), 0x50);
                }
            }
            let rel = |r: Rect| Rect {
                left: r.left - p.left,
                top: r.top - p.top,
                right: r.right - p.left,
                bottom: r.bottom - p.top,
            };
            place(self.find, rel(self.layout.find));
            place(self.sub, rel(self.layout.replace));
            show(self.find, true);
            show(self.sub, self.replacing);
            redraw(self.panel)
        } else {
            show(self.panel, false)
        }
        redraw(self.h)
    }
    pub fn motion(&mut self, kind: u8, delta: i32) {
        let play = supports_motion();
        self.motion = Motion {
            start: play.then(Instant::now),
            gear: kind == 1,
            settings: kind == 2,
            find: kind == 3,
            delta,
            t: if play { 0.0 } else { 1.0 },
        };
        if play {
            unsafe {
                SetTimer(self.h, 2, 15, NIL);
            }
        }
    }
    pub fn animate(&mut self) {
        if let Some(start) = self.motion.start {
            let seconds = if self.motion.settings { 0.320 } else { 0.180 };
            let elapsed = (start.elapsed().as_secs_f64() / seconds).min(1.);
            self.motion.t = 1. - (1. - elapsed).powi(3);
            if elapsed >= 1. {
                unsafe {
                    KillTimer(self.h, 2);
                }
                self.motion.start = None
            }
            if self.motion.gear {
                dirty(self.h, self.layout.rect(Hit::Settings))
            } else if self.motion.delta != 0 {
                dirty(self.h, self.layout.title)
            } else {
                self.reflow()
            }
        }
    }
    pub fn switch(&mut self, i: usize) -> bool {
        self.opening.preserve_active();
        self.switch_prepared(i, None)
    }
    pub fn switch_prepared(&mut self, i: usize, prepared: Option<&[u16]>) -> bool {
        if i >= self.pages.len() {
            return false;
        }
        let old = self.active();
        let h = self.edit();
        self.capture(old, false);
        if !self.load_prepared_editor(i, prepared) {
            return false;
        }
        if old != i {
            show(h, false);
            let before = self.layout.rect(Hit::Tab(old));
            let after = self.layout.rect(Hit::Tab(i));
            if before.width() > 0 && after.width() > 0 {
                self.motion(4, before.left - after.left)
            }
        }
        self.docs.active = i;
        self.settings = false;
        self.keyboard = Hit::None;
        self.settings_scroll = 0;
        self.flash = None;
        self.hot = Hit::None;
        self.expire_status();
        self.reflow();
        self.status();
        self.caption();
        focus(self.edit());
        self.schedule();
        true
    }
    pub fn new_tab(&mut self, md: bool) {
        let tab = if md {
            self.prefs.formatting = true;
            Tab {
                markdown: 2,
                ..Tab::default()
            }
        } else {
            Tab::default()
        };
        self.push(tab, md);
        let i = self.pages.len() - 1;
        if !self.switch(i) {
            self.pages.pop();
            self.docs.tabs.pop();
        }
    }
    pub fn choose(&mut self) {
        if let Some(path) = pick_file(self.h, false, None, self.ru, false, false) {
            if self.prefs.tabs {
                self.open_paths_from_ui(vec![path]);
            } else {
                self.fork(Some(path))
            }
        }
    }
    pub fn fork(&self, path: Option<PathBuf>) {
        if let Err(e) = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--new-window")
                .arg("--")
                .args(path)
                .spawn()
        }) {
            error(self.h, crate::locale::describe(&e, self.ru))
        }
    }
    pub fn capture(&mut self, i: usize, content: bool) {
        let Some(p) = self.pages.get_mut(i) else {
            return;
        };
        let h = p.h;
        if h.is_null() {
            return;
        }
        let t = &mut self.docs.tabs[i];
        t.selection = selection(h);
        t.first_line = send(h, EM_GETFIRSTVISIBLELINE, 0, 0) as _;
        if send(h, EM_GETMODIFY, 0, 0) != 0 {
            t.dirty = true;
            p.stale = true;
        }
        if content && p.stale {
            let Some(value) = editor_snapshot(h) else {
                return;
            };
            t.text = value.into();
            p.stale = false;
            send(h, EM_SETMODIFY, 0, 0);
        }
    }
    pub fn capture_all(&mut self) -> bool {
        for i in 0..self.pages.len() {
            if !self.snapshot(i) {
                return false;
            }
        }
        true
    }
    pub fn changed(&mut self, h: H) {
        let Some(i) = self.pages.iter().position(|p| p.h == h) else {
            return;
        };
        if send(h, EM_GETMODIFY, 0, 0) == 0 {
            return;
        }
        if i == self.active() {
            self.opening.preserve_active();
        }
        let t = &mut self.docs.tabs[i];
        let p = &mut self.pages[i];
        if crate::rich::is_formatted(h) {
            unsafe {
                SetTimer(self.h, 5, 90, NIL);
            }
        }
        let first = !t.dirty;
        t.dirty = true;
        p.stale = true;
        let mut updated = false;
        if t.path.is_none() {
            let mut buf = [0u16; 128];
            unsafe {
                GetWindowTextW(h, buf.as_mut_ptr(), 128);
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let line = String::from_utf16_lossy(&buf[..end]);
            let name = line.lines().next().unwrap_or("").trim();
            let new = if name.is_empty() {
                if self.ru {
                    "Без имени".into()
                } else {
                    "Untitled".into()
                }
            } else {
                name.chars().take(48).collect()
            };
            if p.title != new {
                p.title = new;
                updated = true;
            }
        }
        if first || updated {
            self.caption();
            dirty(self.h, self.layout.title);
        }
        self.expire_status();
        self.status();
        self.schedule()
    }
    pub fn status(&mut self) {
        let h = self.edit();
        if !h.is_null() && !self.settings {
            self.reflect_style(h);
        }
        if h.is_null() || self.settings || !self.prefs.status {
            return;
        }
        let stream = crate::rich::is_plain(h);
        let (sel, len) = if stream {
            (crate::rich::native_selection(h), crate::rich::native_length(h))
        } else {
            (selection(h), unsafe { GetWindowTextLengthW(h) })
        };
        if self.last_sel == sel && self.last_size == len {
            return;
        }
        self.last_sel = sel;
        self.last_size = len;
        let (line, col, n) = if len <= 32768 {
            let s = text(h);
            let mut lines = 1usize;
            let mut col = 1usize;
            let mut u = 0u32;
            let mut count = 0usize;
            for c in s.chars() {
                if u < sel.1 {
                    if c == '\n' {
                        lines += 1;
                        col = 1
                    } else if c != '\r' {
                        col += 1
                    }
                }
                u += c.len_utf16() as u32;
                if c != '\r' {
                    count += 1
                }
            }
            (lines, col, count)
        } else if sel.1 == 0 {
            (1, 1, len as usize)
        } else {
            let row = if stream {
                crate::rich::native_line_from_char(h, sel.1)
            } else {
                send(h, EM_LINEFROMCHAR, sel.1 as _, 0)
            }.max(0);
            let start = send(h, EM_LINEINDEX, row as _, 0).max(0);
            (
                row as usize + 1,
                (sel.1 as usize).saturating_sub(start as usize) + 1,
                len.max(0) as usize,
            )
        };
        self.status_pos = if self.ru {
            format!("Строка {line}, столбец {col}")
        } else {
            format!("Ln {line}, Col {col}")
        };
        self.status_chars = chars_label(n, sel.1.abs_diff(sel.0) as usize, self.ru);
        dirty(self.h, self.layout.status);
    }
    pub fn save(&mut self, i: usize, save_as: bool) -> bool {
        if i >= self.docs.tabs.len() {
            return false;
        }
        if !self.snapshot(i) {
            return false;
        }
        let t = &self.docs.tabs[i];
        let ask = save_as || t.path.is_none();
        let Some(path) = (if ask {
            pick_file(
                self.h,
                true,
                t.path.as_deref(),
                self.ru,
                self.pages[i].md,
                false,
            )
        } else {
            t.path.clone()
        }) else {
            return false;
        };
        if self
            .docs
            .tabs
            .iter()
            .enumerate()
            .any(|(j, other)| i != j && other.path.as_ref() == Some(&path))
        {
            crate::dialogs::save_prompt::alert(
                self.h,
                self.tr(
                    "Файл открыт в другой вкладке.",
                    "This file is open in another tab.",
                ),
                self.dark,
            );
            return false;
        }
        let mut result = storage::save(&mut self.docs.tabs[i], &path, false);
        if matches!(&result, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists) {
            let body =
                format!("{}\n\n{}", path.display(), self.tr(
                "Файл уже существует или был изменён вне Блокнота. Заменить его содержимое?",
                "This file already exists or was changed externally. Overwrite it?",
            ));
            if !crate::dialogs::save_prompt::overwrite(self.h, &body, self.dark, self.ru) {
                return false;
            }
            result = storage::save(&mut self.docs.tabs[i], &path, true)
        }
        if let Err(e) = result {
            crate::dialogs::save_prompt::alert(
                self.h,
                &format!(
                    "{}\n\n{}",
                    path.display(),
                    crate::locale::describe(&e, self.ru)
                ),
                self.dark,
            );
            return false;
        }
        let p = &mut self.pages[i];
        p.title = title(&self.docs.tabs[i], self.ru);
        p.md = is_md(&path) || self.docs.tabs[i].markdown != 0;
        p.stale = false;
        if !p.h.is_null() {
            send(p.h, EM_SETMODIFY, 0, 0);
        }
        self.prefs.add_recent(&path);
        self.caption();
        self.schedule();
        redraw(self.h);
        true
    }
    pub fn confirm(&mut self, i: usize) -> bool {
        if !self.snapshot(i) {
            return false;
        }
        if !self.docs.tabs[i].dirty {
            return true;
        }
        use crate::dialogs::save_prompt::{confirm, Answer};
        let file = self.pages[i].title.as_str();
        match confirm(self.h, file, self.dark, self.ru) {
            Answer::Save => self.save(i, false),
            Answer::Discard => true,
            Answer::Cancel => false,
        }
    }
    pub fn close_tab(&mut self, i: usize) {
        if i >= self.pages.len() || !self.confirm(i) {
            return;
        }
        self.opening.preserve_active();
        let mut next = self.active();
        let old = self.pages.remove(i);
        self.docs.tabs.remove(i);
        if !old.h.is_null() {
            unsafe {
                DestroyWindow(old.h);
            }
        }
        if self.pages.is_empty() {
            self.docs.active = 0;
            if self.primary {
                let _ = self.prefs.save(&self.dir);
            }
            if let Err(e) = self.store.clear() {
                error(self.h, crate::locale::describe(&e, self.ru))
            }
            self.closing = true;
            unsafe {
                DestroyWindow(self.h);
            }
            return;
        }
        if next > i {
            next -= 1
        }
        next = next.min(self.pages.len() - 1);
        self.docs.active = next;
        self.switch(next);
        self.checkpoint(false);
    }
    pub fn schedule(&mut self) {
        if self.closing {
            return;
        }
        self.scheduled = true;
        unsafe {
            SetTimer(self.h, 1, 1200, NIL);
        }
    }
    pub fn checkpoint(&mut self, final_save: bool) -> bool {
        unsafe {
            KillTimer(self.h, 1);
        }
        self.scheduled = false;
        if self.closing {
            return true;
        }
        if !final_save && self.store.busy() {
            self.checkpoint_queued = true;
            return true;
        }
        self.checkpoint_queued = false;
        if !self.capture_all() {
            return false;
        }
        if self.primary {
            if unsafe { IsIconic(self.h) } == 0 {
                self.prefs.maximized = unsafe { IsZoomed(self.h) } != 0;
                if !self.prefs.maximized {
                    let r = window(self.h);
                    self.prefs.window = Some([r.l, r.t, r.w(), r.h()]);
                }
            }
            if let Err(e) = self.prefs.save(&self.dir) {
                if final_save {
                    error(self.h, crate::locale::describe(&e, self.ru));
                    return false;
                }
            }
        }
        if self.prefs.restore && !final_save && self.store.start(self.docs.clone()).is_ok() {
            if unsafe { SetTimer(self.h, 9, 120, NIL) } != 0 {
                return true;
            }
            // No completion timer available: still account for the write.
            let result = self.store.wait().unwrap_or(Ok(()));
            return self.checkpoint_result(result, false);
        }
        let result = if self.prefs.restore {
            self.store.save_now(&self.docs)
        } else {
            self.store.clear()
        };
        unsafe {
            KillTimer(self.h, 9);
        }
        self.checkpoint_result(result, final_save)
    }
    pub fn poll_checkpoint(&mut self) {
        if let Some(result) = self.store.poll() {
            unsafe {
                KillTimer(self.h, 9);
            }
            self.checkpoint_result(result, false);
            if self.checkpoint_queued && !self.scheduled && !self.closing {
                self.checkpoint(false);
            }
        }
    }
    fn checkpoint_result(&mut self, result: std::io::Result<()>, final_save: bool) -> bool {
        if let Err(e) = result {
            if final_save || !self.background_error {
                error(
                    self.h,
                    format!(
                        "{}\n\n{}",
                        self.tr(
                            "Не удалось записать сеанс. Сохраните важные файлы вручную.",
                            "Could not write the session. Please save important files manually."
                        ),
                        crate::locale::describe(&e, self.ru)
                    ),
                );
            }
            self.background_error = true;
            return false;
        }
        self.background_error = false;
        true
    }
    pub fn close(&mut self) -> bool {
        if self.closing {
            return true;
        }
        popup::close();
        if !self.prefs.restore {
            for i in 0..self.pages.len() {
                if !self.confirm(i) {
                    return false;
                }
            }
        }
        if !self.checkpoint(true) {
            return false;
        }
        self.closing = true;
        unsafe {
            DestroyWindow(self.h);
        }
        true
    }
}

// The EDIT can contain an incomplete surrogate pair briefly during input.
// Never serialize a partial WM_GETTEXT result, replace a surrogate with U+FFFD
// on disk, or mistake a failed read for the user deliberately emptying a file.
fn editor_snapshot(h: H) -> Option<String> {
    if crate::rich::is_rich(h) {
        return crate::rich::read(h);
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn SetLastError(e: u32);
        fn GetLastError() -> u32;
    }
    unsafe {
        SetLastError(0);
        let n = GetWindowTextLengthW(h);
        if n < 0 || n == i32::MAX || (n == 0 && GetLastError() != 0) {
            return None;
        }
        let mut v = Vec::new();
        v.try_reserve_exact(n as usize + 1).ok()?;
        v.resize(n as usize + 1, 0u16);
        SetLastError(0);
        if GetWindowTextW(h, v.as_mut_ptr(), n + 1) != n || (n == 0 && GetLastError() != 0) {
            return None;
        }
        String::from_utf16(&v[..n as usize]).ok()
    }
}
impl App {
    pub fn snapshot(&mut self, i: usize) -> bool {
        self.capture(i, true);
        if !self.pages[i].stale {
            return true;
        }
        error(self.h,self.tr("Не удалось прочитать текст целиком. Проверьте ввод. Файл не изменён.","Could not read the complete text. Check your input. The file has not been changed."));
        false
    }
}
