//! Windows 11 chrome for folio. All rectangles are in client pixels.
//! The caller keeps keyboard shortcuts/native window behaviour and owns all HWNDs.
use std::ffi::c_void;

pub type Hdc = *mut c_void;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Hit {
    #[default]
    None,
    Drag,
    Icon,
    Minimize,
    Maximize,
    Close,
    Tab(usize),
    TabClose(usize),
    AddTab,
    PrevTabs,
    NextTabs,
    File,
    Edit,
    View,
    Settings,
    Back,
    More,
    Heading,
    List,
    Bold,
    Italic,
    Strike,
    Link,
    Table, // Table/image insert flyout.
    ClearFormat,
    FindExpand,
    FindNext,
    FindPrev,
    FindOptions,
    FindClose,
    Replace,
    ReplaceAll,
    FindPanel,
    ThemeSetting,
    FontSetting,
    WrapSetting,
    FormatSetting,
    SpellSetting,
    OpenSetting,
    SessionSetting,
    RecentSetting,
    About,
    SettingsScroll,
    Zoom,
    Eol,
    Encoding,
    StatusFormat,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct TabView<'a> {
    pub title: &'a str,
    pub dirty: bool,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct View<'a> {
    pub tabs: &'a [TabView<'a>],
    pub active: usize,
    pub first_tab: usize,
    pub hot: Hit,
    pub keyboard: Hit,
    pub pushed: Hit,
    pub dark: bool,
    pub ru: bool,
    pub maximized: bool,
    pub mica: bool,
    pub native_caption: bool,
    pub caption_inset: i32,
    pub caption_top: i32,
    pub focused: bool,
    pub settings: bool,
    pub show_status: bool,
    pub status_pos: &'a str,
    pub status_chars: &'a str,
    pub status_format: &'a str,
    pub zoom: u32,
    pub eol: &'a str,
    pub encoding: &'a str,
    pub show_find: bool,
    pub show_replace: bool,
    pub find_focus: bool,
    pub replace_focus: bool,
    pub wrap: bool,
    pub formatting: bool,
    pub markdown: bool,
    pub spelling: bool,
    pub format_active: u32,
    pub theme: u8, // 0 = system, 1 = light, 2 = dark
    pub font: &'a str,
    pub open_tab: bool,
    pub session: bool,
    pub recent: bool,
    pub settings_shift: i32,
    pub find_shift: i32,
    pub tab_offset: i32,
    pub gear_turn: u8,
    pub settings_scroll: i32, // client pixels, layout clamps this value
}

#[derive(Default, Debug)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
    pub title: Rect,
    pub menu: Rect,
    pub editor: Rect,
    pub status: Rect,
    pub panel: Rect,
    pub find: Rect,
    pub replace: Rect, // parent paints panel, app places child edits on find/replace
    pub first_tab: usize,
    pub visible_tabs: usize,
    pub settings_max_scroll: i32,
    pub regions: Vec<(Hit, Rect)>,
}
impl Layout {
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        self.regions
            .iter()
            .rev()
            .find(|&(_, r)| r.contains(x, y))
            .map(|&(h, _)| h)
            .unwrap_or_default()
    }
    pub fn rect(&self, what: Hit) -> Rect {
        self.regions
            .iter()
            .find(|&&(h, _)| h == what)
            .map(|&(_, r)| r)
            .unwrap_or_default()
    }
}

pub fn layout(w: i32, h: i32, dpi: u32, v: &View<'_>) -> Layout {
    make_layout(w, h, dpi, v)
}
/// Supply a BeginPaint or equivalent DC; this function saves/restores all DC settings.
pub unsafe fn paint(hdc: Hdc, l: &Layout, v: &View<'_>) {
    unsafe { render(hdc, l, v) }
}

pub unsafe fn paint_panel(hdc: Hdc, l: &Layout, v: &View<'_>) {
    unsafe { render_panel(hdc, l, v) }
}
/// Returns Win32 COLORREF values: paper, ink, search field.
pub fn palette(dark: bool) -> (u32, u32, u32) {
    let p = Colors::new(dark);
    (
        win_color(p.paper),
        if dark { win_color(p.fg) } else { 0 },
        win_color(p.field),
    )
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right: right.max(left),
        bottom: bottom.max(top),
    }
}
impl Rect {
    fn inset(self, x: i32, y: i32) -> Self {
        rect(self.left + x, self.top + y, self.right - x, self.bottom - y)
    }
    fn offset(self, x: i32, y: i32) -> Self {
        rect(self.left + x, self.top + y, self.right + x, self.bottom + y)
    }
    fn intersect(self, other: Rect) -> Self {
        rect(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }
    fn cx(self) -> i32 {
        self.left + self.width() / 2
    }
    fn cy(self) -> i32 {
        self.top + self.height() / 2
    }
}
impl Layout {
    fn put(&mut self, hit: Hit, bounds: Rect) {
        let bounds = bounds.intersect(rect(0, 0, self.width, self.height));
        if bounds.width() > 0 && bounds.height() > 0 {
            self.regions.push((hit, bounds));
        }
    }
    fn d(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
}
fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi.clamp(48, 768) as i32 + n.signum() * 48) / 96
}
fn tx<'a>(v: &View, ru: &'a str, en: &'a str) -> &'a str {
    if v.ru {
        ru
    } else {
        en
    }
}
const TOOLBAR_WIDTH: i32 = 328;
const BUTTONS: [(Hit, i32); 8] = [
    (Hit::Heading, 56),
    (Hit::List, 56),
    (Hit::Bold, 32),
    (Hit::Italic, 32),
    (Hit::Strike, 32),
    (Hit::Link, 32),
    (Hit::Table, 56),
    (Hit::ClearFormat, 32),
];

fn make_layout(w: i32, h: i32, dpi: u32, v: &View<'_>) -> Layout {
    let (w, h) = (w.max(0), h.max(0));
    let d = |i| scale(i, dpi);
    let top = v.caption_top.clamp(0, h);
    let title_h = (top + d(40)).min(h);
    let mut l = Layout {
        width: w,
        height: h,
        dpi,
        title: rect(0, top, w, title_h),
        ..Default::default()
    };
    l.put(Hit::Drag, l.title);
    let cap = d(46).min(w / 3);
    for (i, hit) in [Hit::Close, Hit::Maximize, Hit::Minimize]
        .iter()
        .enumerate()
    {
        let right = w - i as i32 * cap;
        l.put(*hit, rect(right - cap, top, right, title_h));
    }
    let cap_left = (w - (3 * cap).max(v.caption_inset)).max(0);
    if v.settings {
        l.put(
            Hit::Back,
            rect(d(4), top + d(4), d(40).min(cap_left), title_h - d(4)),
        );
        l.put(Hit::Icon, rect(d(40), top, d(74).min(cap_left), title_h));
        locate_settings(&mut l, v);
        return l;
    }
    let tab_start = d(46).min(cap_left.max(0));
    l.put(Hit::Icon, rect(0, top, tab_start, title_h));
    let count = v.tabs.len();
    let active = v.active.min(count.saturating_sub(1));
    let button_w = d(32);
    let minimum_gap = if cap_left - tab_start >= d(170) {
        d(28)
    } else {
        d(2)
    };
    let tab_area = (cap_left - tab_start - button_w - minimum_gap - d(4)).max(0);
    let overflow = count.saturating_mul(d(100) as usize) > tab_area as usize && count > 1;
    // WinUI TabView: 100..240 DIP per slot, 32×24 DIP nav controls.
    // When even a single slot will not fit, retain a compact pair of arrows.
    let arrows = if !overflow {
        0
    } else if tab_area >= d(164) {
        d(32)
    } else if tab_area >= d(95) {
        d(18)
    } else {
        0
    };
    let room = (tab_area - 2 * arrows).max(0);
    let visible = if count == 0 || room == 0 {
        0
    } else {
        count.min((room / d(100).max(1)).max(1) as usize)
    };
    let first = if visible == 0 {
        0
    } else {
        v.first_tab
            .min(active)
            .max((active + 1).saturating_sub(visible))
            .min(count - visible)
    };
    l.first_tab = first;
    l.visible_tabs = visible;
    let mut x = tab_start;
    if arrows > 0 {
        l.put(Hit::PrevTabs, rect(x, top + d(11), x + arrows, top + d(35)));
        x += arrows;
    }
    let tabw = (room / (visible.max(1) as i32)).min(d(240));
    for i in first..first + visible {
        let r = rect(x, top + d(8), x + tabw, title_h);
        l.put(Hit::Tab(i), r);
        if tabw >= d(74) {
            l.put(
                Hit::TabClose(i),
                rect(
                    r.right - d(36),
                    r.top + d(4),
                    r.right - d(4),
                    r.bottom - d(4),
                ),
            );
        }
        x += tabw;
    }
    if arrows > 0 {
        l.put(Hit::NextTabs, rect(x, top + d(11), x + arrows, top + d(35)));
        x += arrows;
    }
    x += d(3);
    l.put(
        Hit::AddTab,
        rect(x, top + d(11), (x + button_w).min(cap_left), top + d(35)),
    );
    let menu_h = d(32);
    let menu_bottom = (title_h + menu_h).min(h);
    l.menu = rect(0, title_h, w, menu_bottom);
    let menu_start = d(4);
    let right_btn = (w - d(8)).max(0);
    let ctrl_left = right_btn - d(32);
    let menu_widths = if v.ru { [56, 88, 88] } else { [42, 44, 52] };
    let mut x = menu_start;
    for (&hit, &sw) in [Hit::File, Hit::Edit, Hit::View].iter().zip(&menu_widths) {
        let r = (x + d(sw)).min(ctrl_left);
        if r > x + d(24) {
            l.put(hit, rect(x, title_h, r, menu_bottom));
        }
        x = r;
    }

    // Keep the measured strip centred and independent of document mode.
    // If the whole strip can't fit without overlapping ordinary menus, give it
    // one always-available overflow instead of a truncated row of icons.
    let left = (w - d(TOOLBAR_WIDTH)) / 2;
    let full = left >= x + d(8) && left + d(TOOLBAR_WIDTH) <= ctrl_left - d(8);
    l.put(
        if full { Hit::Settings } else { Hit::More },
        rect(ctrl_left, title_h, right_btn, menu_bottom),
    );
    if full {
        let mut offset = 0;
        for (hit, width) in BUTTONS {
            l.put(
                hit,
                rect(
                    left + d(offset),
                    title_h,
                    left + d(offset + width),
                    menu_bottom,
                ),
            );
            offset += width;
        }
    }
    let start = (menu_bottom + 1).min(h);
    if v.show_status && h >= start + d(56) {
        l.status = rect(0, h - d(32), w, h);
    }
    let end = if l.status.height() > 0 {
        l.status.top
    } else {
        h
    };
    l.editor = rect(0, start, w, end);
    if l.status.height() > 0 {
        let cells = status_rects(&l, v);
        for (hit, cell) in [Hit::StatusFormat, Hit::Zoom, Hit::Eol, Hit::Encoding]
            .into_iter()
            .zip(&cells[2..])
        {
            l.put(hit, *cell);
        }
    }
    if v.show_find {
        locate_find(&mut l, v);
    }
    l
}

fn status_rects(l: &Layout, v: &View) -> [Rect; 6] {
    let d = |n| l.d(n);
    let w = l.status.width();
    let pad = if w >= d(500) { d(16) } else { 0 };
    let mut cols = [
        d(if v.ru { 138 } else { 88 }),
        d(200),
        if v.formatting { d(200) } else { 0 },
        d(60),
        d(160),
        d(128),
    ];
    // Do not leave an ellipsis on every column at narrow sizes: retain useful
    // cursor and encoding labels, then fit the other cells if space permits.
    if w < d(500) {
        cols[0] += d(4);
        cols[1] = 0;
        cols[2] = 0;
    }
    let gap = d(8);
    let span = |a: &[i32; 6]| {
        a.iter().sum::<i32>()
            + (a.iter().filter(|n| **n > 0).count().saturating_sub(1) as i32) * gap
    };
    let avail = (w - 2 * pad).max(0);
    let mut missing = (span(&cols) - avail).max(0);
    for &(id, min) in &[
        (5, 72),
        (4, 111),
        (1, 100),
        (3, 50),
        (2, 150),
        (2, 0),
        (1, 0),
        (4, 0),
        (5, 0),
        (0, 0),
    ] {
        if missing <= 0 {
            break;
        }
        let rem = if min == 0 {
            cols[id]
        } else {
            (cols[id] - d(min)).max(0).min(missing)
        };
        cols[id] -= rem;
        missing = (span(&cols) - avail).max(0);
    }
    let extra = (avail - span(&cols)).max(0);
    let mut x = pad;
    let mut rc = [Rect::default(); 6];
    let mut used = false;
    for (i, &size) in cols.iter().enumerate() {
        if i == 3 {
            x += extra
        }
        if size == 0 {
            continue;
        }
        if used {
            x += gap
        }
        rc[i] = rect(
            if i == 0 && pad == 0 { x + d(4) } else { x },
            l.status.top + 1,
            (x + size).min(w),
            l.status.bottom,
        );
        x += size;
        used = true;
    }
    rc
}

fn locate_find(l: &mut Layout, v: &View) {
    let dpi = l.dpi;
    let d = |n| scale(n, dpi);
    // Keep both corners of the floating search panel clear of the native
    // vertical scrollbar. The Win32 EDIT still owns the full scroll range.
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
    }
    let scrollbar = unsafe { GetSystemMetricsForDpi(2, dpi) }.clamp(0, d(40));
    let maxw = (l.width - d(16) - scrollbar).max(0);
    let pw = d(550).min(maxw);
    let ph = d(if v.show_replace { 96 } else { 56 });
    let py = (l.editor.top + d(8) + v.find_shift)
        .max(l.title.bottom)
        .min((l.height - ph).max(l.title.bottom));
    let px = l.width - pw - d(8) - scrollbar;
    l.panel = rect(px, py, px + pw, (py + ph).min(l.height));
    l.put(Hit::FindPanel, l.panel);
    let y = py + d(12);
    let left = px + d(10);
    let right = px + pw - d(10);
    let bw = d(32);
    let g = if pw >= d(380) { d(10) } else { d(3) };
    l.put(Hit::FindExpand, rect(left, y, left + bw, y + bw));
    let mut x = right;
    let controls = if pw < d(308) {
        &[Hit::FindClose, Hit::FindOptions][..]
    } else {
        &[
            Hit::FindClose,
            Hit::FindOptions,
            Hit::FindPrev,
            Hit::FindNext,
        ]
    };
    for &hit in controls {
        l.put(hit, rect(x - bw, y, x, y + bw));
        x -= bw + g;
    }
    let start = left + bw + g;
    l.find = rect(start + d(9), y + d(5), x - d(9), y + d(27));
    if v.show_replace {
        let y = y + d(40);
        let mut x = right;
        let available = x - start;
        let widths = if v.ru { [100, 90] } else { [92, 90] };
        let compact = available < d(320);
        for (&hit, &sz) in [Hit::ReplaceAll, Hit::Replace].iter().zip(&widths) {
            let size = if compact { d(40) } else { d(sz) };
            l.put(hit, rect(x - size, y, x, y + bw));
            x -= size + g;
        }
        l.replace = rect(start + d(9), y + d(5), x - d(9), y + d(27));
    }
}

include!("ui/drawing.rs");
include!("ui/chrome.rs");
include!("ui/settings.rs");
