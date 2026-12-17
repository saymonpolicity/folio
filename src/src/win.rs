//! Narrow, dependency-free Win32 surface. Windows x64; only OS-supplied DLLs.
#![allow(non_snake_case, dead_code)]
use crate::ui::Rect;
use std::{
    ffi::c_void,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
pub type H = *mut c_void;
pub const NIL: H = null_mut();
pub type Proc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Rc {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
impl Rc {
    pub fn w(self) -> i32 {
        self.r - self.l
    }
    pub fn h(self) -> i32 {
        self.b - self.t
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Msg {
    pub hwnd: H,
    pub id: u32,
    pub w: usize,
    pub l: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}
#[repr(C)]
pub struct Paint {
    pub dc: H,
    pub erase: i32,
    pub rect: Rc,
    pub restore: i32,
    pub update: i32,
    pub reserved: [u8; 32],
}
#[repr(C)]
pub struct WindowClass {
    pub style: u32,
    pub proc: Proc,
    pub class_extra: i32,
    pub wnd_extra: i32,
    pub instance: H,
    pub icon: H,
    pub cursor: H,
    pub background: H,
    pub menu: *const u16,
    pub name: *const u16,
}
#[repr(C)]
pub struct Track {
    pub size: u32,
    pub flags: u32,
    pub hwnd: H,
    pub time: u32,
}
#[repr(C)]
pub struct CopyData {
    pub id: usize,
    pub bytes: u32,
    pub data: *const c_void,
}
#[repr(C)]
pub struct MinMax {
    pub reserved: Point,
    pub max: Point,
    pub pos: Point,
    pub min_track: Point,
    pub max_track: Point,
}
#[repr(C)]
pub struct MonitorInfo {
    pub size: u32,
    pub monitor: Rc,
    pub work: Rc,
    pub flags: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LogFont {
    pub height: i32,
    pub width: i32,
    pub escape: i32,
    pub orientation: i32,
    pub weight: i32,
    pub italic: u8,
    pub underline: u8,
    pub strike: u8,
    pub charset: u8,
    pub out: u8,
    pub clip: u8,
    pub quality: u8,
    pub pitch: u8,
    pub face: [u16; 32],
}
#[repr(C)]
struct ChooseFont {
    size: u32,
    owner: H,
    dc: H,
    font: *mut LogFont,
    point: i32,
    flags: u32,
    color: u32,
    data: isize,
    hook: H,
    template: *const u16,
    instance: H,
    style: *mut u16,
    font_type: u16,
    pad: u16,
    min: i32,
    max: i32,
}
#[repr(C)]
struct OpenFile {
    size: u32,
    owner: H,
    instance: H,
    filter: *const u16,
    custom: *mut u16,
    num: u32,
    index: u32,
    file: *mut u16,
    max: u32,
    title: *mut u16,
    max_title: u32,
    initial: *const u16,
    caption: *const u16,
    flags: u32,
    offset: u16,
    ext: u16,
    def_ext: *const u16,
    data: isize,
    hook: H,
    template: *const u16,
    res: H,
    res2: u32,
    flags_ex: u32,
}
#[repr(C)]
#[derive(Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millis: u16,
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(c: *const WindowClass) -> u16;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: H,
        menu: H,
        instance: H,
        param: H,
    ) -> H;
    pub fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn SetProcessDpiAwarenessContext(ctx: H) -> i32;
    pub fn GetDpiForWindow(h: H) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn GetSystemMetricsForDpi(k: i32, dpi: u32) -> i32;
    pub fn GetSystemMetrics(k: i32) -> i32;
    pub fn IsWindowVisible(h: H) -> i32;
    pub fn DestroyWindow(h: H) -> i32;
    pub fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    pub fn GetMessageW(m: *mut Msg, h: H, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(m: *const Msg) -> i32;
    pub fn DispatchMessageW(m: *const Msg) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    pub fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn SendMessageTimeoutW(
        h: H,
        m: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    pub fn GetClientRect(h: H, rect: *mut Rc) -> i32;
    pub fn GetWindowRect(h: H, rect: *mut Rc) -> i32;
    pub fn InvalidateRect(h: H, rect: *const Rc, erase: i32) -> i32;
    pub fn BeginPaint(h: H, p: *mut Paint) -> H;
    pub fn EndPaint(h: H, p: *const Paint) -> i32;
    pub fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, height: i32, flags: u32) -> i32;
    pub fn ShowWindow(h: H, cmd: i32) -> i32;
    pub fn UpdateWindow(h: H) -> i32;
    pub fn IsWindow(h: H) -> i32;
    pub fn IsZoomed(h: H) -> i32;
    pub fn IsIconic(h: H) -> i32;
    pub fn SetFocus(h: H) -> H;
    pub fn GetFocus() -> H;
    pub fn GetActiveWindow() -> H;
    pub fn SetForegroundWindow(h: H) -> i32;
    pub fn SetWindowTextW(h: H, s: *const u16) -> i32;
    pub fn GetWindowTextLengthW(h: H) -> i32;
    pub fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    pub fn GetDlgCtrlID(h: H) -> i32;
    pub fn GetParent(h: H) -> H;
    pub fn SetWindowLongPtrW(h: H, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(h: H, index: i32) -> isize;
    pub fn MessageBoxW(owner: H, t: *const u16, name: *const u16, flags: u32) -> i32;
    pub fn LoadCursorW(instance: H, id: *const u16) -> H;
    pub fn LoadIconW(instance: H, id: *const u16) -> H;
    fn LoadImageW(module: H, id: *const u16, kind: u32, width: i32, height: i32, flags: u32) -> H;
    pub fn SetCursor(cursor: H) -> H;
    pub fn GetCursorPos(pos: *mut Point) -> i32;
    pub fn ScreenToClient(h: H, pos: *mut Point) -> i32;
    pub fn ClientToScreen(h: H, pos: *mut Point) -> i32;
    pub fn GetKeyState(k: i32) -> i16;
    pub fn SetCapture(h: H) -> H;
    pub fn ReleaseCapture() -> i32;
    pub fn GetCapture() -> H;
    pub fn TrackMouseEvent(t: *mut Track) -> i32;
    pub fn SetTimer(h: H, id: usize, ms: u32, p: H) -> usize;
    pub fn KillTimer(h: H, id: usize) -> i32;
    pub fn HideCaret(h: H) -> i32;
    pub fn ShowCaret(h: H) -> i32;
    pub fn GetCaretPos(pos: *mut Point) -> i32;

    pub fn FindWindowW(class: *const u16, title: *const u16) -> H;
    pub fn GetSystemMenu(h: H, revert: i32) -> H;
    pub fn TrackPopupMenu(
        menu: H,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        h: H,
        rect: *const Rc,
    ) -> i32;
    pub fn MonitorFromWindow(h: H, flags: u32) -> H;
    pub fn MonitorFromPoint(p: Point, flags: u32) -> H;
    pub fn GetMonitorInfoW(h: H, info: *mut MonitorInfo) -> i32;
    pub fn DrawTextW(dc: H, t: *const u16, n: i32, r: *mut Rc, f: u32) -> i32;
    pub fn FillRect(dc: H, r: *const Rc, b: H) -> i32;
    pub fn GetSysColor(id: i32) -> u32;
    pub fn IsClipboardFormatAvailable(format: u32) -> i32;
    pub fn GetDC(h: H) -> H;
    pub fn ReleaseDC(h: H, dc: H) -> i32;
    pub fn DestroyIcon(icon: H) -> i32;
    pub fn SetWindowRgn(h: H, rgn: H, redraw: i32) -> i32;
    pub fn GetDoubleClickTime() -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(n: *const u16) -> H;
    pub fn LoadLibraryExW(name: *const u16, reserved: H, flags: u32) -> H;
    pub fn GetProcAddress(h: H, name: *const u8) -> H;
    pub fn GetUserDefaultUILanguage() -> u16;
    pub fn GetLocalTime(t: *mut LocalTime);
    pub fn GetDateFormatEx(
        locale: *const u16,
        flags: u32,
        t: *const LocalTime,
        format: *const u16,
        out: *mut u16,
        n: i32,
        cal: *const u16,
    ) -> i32;
    pub fn GetTimeFormatEx(
        locale: *const u16,
        flags: u32,
        t: *const LocalTime,
        format: *const u16,
        out: *mut u16,
        n: i32,
    ) -> i32;
    pub fn GetStartupInfoW(info: *mut c_void);
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateSolidBrush(c: u32) -> H;
    pub fn CreatePen(style: i32, width: i32, c: u32) -> H;
    pub fn CreateFontIndirectW(lf: *const LogFont) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn GetStockObject(i: i32) -> H;
    pub fn SetTextColor(dc: H, c: u32) -> u32;
    pub fn SetBkColor(dc: H, c: u32) -> u32;
    pub fn SetBkMode(dc: H, mode: i32) -> i32;
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    pub fn BitBlt(dest: H, x: i32, y: i32, w: i32, h: i32, src: H, sx: i32, sy: i32, f: u32)
        -> i32;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn RoundRect(dc: H, x: i32, y: i32, r: i32, b: i32, ew: i32, eh: i32) -> i32;
    pub fn CreateRoundRectRgn(x: i32, y: i32, r: i32, b: i32, cx: i32, cy: i32) -> H;

    pub fn GetDeviceCaps(h: H, i: i32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        h: H,
        key: *const u16,
        name: *const u16,
        flags: u32,
        t: *mut u32,
        d: H,
        sz: *mut u32,
    ) -> i32;
}

pub const WM_NCCALCSIZE: u32 = 0x83;
pub const WM_NCHITTEST: u32 = 0x84;
pub const WM_GETMINMAXINFO: u32 = 0x24;
pub const WM_CLOSE: u32 = 0x10;
pub const WM_DESTROY: u32 = 2;
pub const WM_PAINT: u32 = 15;
pub const WM_SIZE: u32 = 5;
pub const WM_COMMAND: u32 = 273;
pub const WM_TIMER: u32 = 275;
pub const WM_KEYDOWN: u32 = 256;
pub const WM_SYSKEYDOWN: u32 = 260;
pub const WM_SETFOCUS: u32 = 7;
pub const WM_KILLFOCUS: u32 = 8;
pub const WM_ERASEBKGND: u32 = 20;
pub const WM_SETFONT: u32 = 48;
pub const WM_LBUTTONUP: u32 = 514;
pub const WM_LBUTTONDOWN: u32 = 513;
pub const WM_MOUSEMOVE: u32 = 512;
pub const WM_MOUSEWHEEL: u32 = 522;
pub const WM_RBUTTONUP: u32 = 517;
pub const WM_MOUSELEAVE: u32 = 675;
pub const WM_MBUTTONUP: u32 = 520;
pub const WM_CONTEXTMENU: u32 = 123;
pub const WM_COPYDATA: u32 = 74;
pub const WM_SYSCOMMAND: u32 = 274;
pub const WM_HOTKEY: u32 = 786;
pub const WM_DROPFILES: u32 = 563;
pub const WM_FIND: u32 = 0x8001;
pub const WM_ACTION: u32 = 0x8002;
pub const WM_EDITED: u32 = 0x8003;
pub const WM_LAYOUT: u32 = 0x8004;
pub const WM_REFRESH: u32 = 0x8005;
pub const WM_FRAME_READY: u32 = 0x8006;
pub const WM_OPEN_READY: u32 = 0x8007;
pub const EM_GETSEL: u32 = 0xb0;
pub const EM_SETSEL: u32 = 0xb1;
pub const EM_LINESCROLL: u32 = 0xb6;
pub const EM_SCROLLCARET: u32 = 0xb7;
pub const EM_GETMODIFY: u32 = 0xb8;
pub const EM_SETMODIFY: u32 = 0xb9;
pub const EM_GETLINECOUNT: u32 = 0xba;
pub const EM_LINEINDEX: u32 = 0xbb;
pub const EM_REPLACESEL: u32 = 0xc2;
pub const EM_LIMITTEXT: u32 = 0xc5;
pub const EM_CANUNDO: u32 = 0xc6;
pub const EM_UNDO: u32 = 0xc7;
pub const EM_LINEFROMCHAR: u32 = 0xc9;
pub const EM_GETFIRSTVISIBLELINE: u32 = 0xce;
pub const EM_SETMARGINS: u32 = 0xd3;
pub const EM_GETMARGINS: u32 = 0xd4;
pub const EM_SETRECT: u32 = 0xb3;
pub const WS_CHILD: u32 = 0x40000000;
pub const WS_VISIBLE: u32 = 0x10000000;
pub const WS_POPUP: u32 = 0x80000000;
pub const WM_CTLCOLORSTATIC: u32 = 312;
pub const WM_CTLCOLOREDIT: u32 = 307;
pub const EN_CHANGE: usize = 0x300;
pub const MB_ERROR: u32 = 0x10;
pub const MB_WARN: u32 = 0x30;
pub const YES: i32 = 6;
pub const NO: i32 = 7;
pub const MAIN: &str = "folio.Window.v1";
pub const PANEL: &str = "folio.Panel.v1";
pub const POPUP: &str = "folio.Popup.v1";
pub const DIALOG: &str = "folio.Dialog.v1";
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub fn px(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}
pub fn x(l: isize) -> i32 {
    (l as i16) as i32
}
pub fn y(l: isize) -> i32 {
    ((l >> 16) as i16) as i32
}
pub fn down(k: i32) -> bool {
    unsafe { GetKeyState(k) < 0 }
}
pub fn text(h: H) -> String {
    if crate::rich::is_rich(h) {
        return crate::rich::read(h).unwrap_or_default();
    }
    unsafe {
        if h.is_null() {
            return String::new();
        }
        let mut v = vec![0; GetWindowTextLengthW(h).max(0) as usize + 1];
        let n = GetWindowTextW(h, v.as_mut_ptr(), v.len() as i32);
        String::from_utf16_lossy(&v[..n.max(0) as usize])
    }
}
pub fn set_text(h: H, s: &str) -> bool {
    unsafe { SetWindowTextW(h, wide(s).as_ptr()) != 0 }
}
pub fn send(h: H, id: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, id, w, l) }
}
pub fn post(h: H, id: u32, w: usize, l: isize) {
    unsafe {
        PostMessageW(h, id, w, l);
    }
}
pub fn redraw(h: H) {
    if !h.is_null() {
        unsafe {
            InvalidateRect(h, null(), 0);
        }
    }
}
pub fn dirty(h: H, r: Rect) {
    if !h.is_null() && r.width() > 0 && r.height() > 0 {
        unsafe {
            InvalidateRect(
                h,
                &Rc {
                    l: r.left,
                    t: r.top,
                    r: r.right,
                    b: r.bottom,
                },
                0,
            );
        }
    }
}
pub fn client(h: H) -> Rc {
    unsafe {
        let mut r = Rc::default();
        GetClientRect(h, &mut r);
        r
    }
}
pub fn window(h: H) -> Rc {
    unsafe {
        let mut r = Rc::default();
        GetWindowRect(h, &mut r);
        r
    }
}
pub fn select(h: H, a: u32, b: u32) {
    if crate::rich::is_rich(h) {
        crate::rich::select(h, a, b);
    } else {
        send(h, EM_SETSEL, a as _, b as _);
    }
    send(h, EM_SCROLLCARET, 0, 0);
}
pub fn selection(h: H) -> (u32, u32) {
    if crate::rich::is_rich(h) {
        return crate::rich::selection(h);
    }
    let (mut a, mut b) = (0u32, 0u32);
    send(
        h,
        EM_GETSEL,
        &mut a as *mut u32 as usize,
        &mut b as *mut u32 as isize,
    );
    (a, b)
}
pub fn replace(h: H, s: &str) {
    send(h, EM_REPLACESEL, 1, wide(s).as_ptr() as _);
}
pub fn init_class(s: &str, proc: Proc, icon: H, style: u32) -> bool {
    unsafe {
        let n = wide(s);
        let c = WindowClass {
            style,
            proc,
            class_extra: 0,
            wnd_extra: 0,
            instance: GetModuleHandleW(null()),
            icon,
            cursor: LoadCursorW(NIL, 32512usize as _),
            background: NIL,
            menu: null(),
            name: n.as_ptr(),
        };
        RegisterClassW(&c) != 0
    }
}
pub fn create(ex: u32, class: &str, title: &str, style: u32, r: Rc, parent: H, id: usize) -> H {
    unsafe {
        CreateWindowExW(
            ex,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            style,
            r.l,
            r.t,
            r.w(),
            r.h(),
            parent,
            id as H,
            GetModuleHandleW(null()),
            NIL,
        )
    }
}
pub fn place(h: H, r: Rect) {
    if !h.is_null() {
        unsafe {
            SetWindowPos(h, NIL, r.left, r.top, r.width(), r.height(), 0x4 | 0x10);
        }
    }
}
pub fn show(h: H, on: bool) {
    if !h.is_null() {
        unsafe {
            ShowWindow(h, if on { 8 } else { 0 });
        }
    }
}
pub fn focus(h: H) {
    if !h.is_null() {
        unsafe {
            SetFocus(h);
        }
    }
}
pub fn track(h: H) {
    unsafe {
        TrackMouseEvent(&mut Track {
            size: size_of::<Track>() as _,
            flags: 2,
            hwnd: h,
            time: 0,
        });
    }
}
pub fn msg(h: H, t: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(h, wide(t).as_ptr(), wide("folio").as_ptr(), flags) }
}
pub fn error(h: H, t: impl std::fmt::Display) {
    msg(h, &t.to_string(), MB_ERROR);
}
pub fn system_dark() -> bool {
    unsafe {
        let mut v = 1u32;
        let mut sz = 4;
        RegGetValueW(
            0x80000001u32 as i32 as isize as _,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            16,
            null_mut(),
            &mut v as *mut _ as _,
            &mut sz,
        ) == 0
            && v == 0
    }
}
pub fn local_time() -> String {
    unsafe {
        let mut t = LocalTime::default();
        GetLocalTime(&mut t);
        let mut a = [0; 80];
        let mut b = [0; 80];
        let n = GetTimeFormatEx(null(), 2, &t, null(), a.as_mut_ptr(), 80);
        let m = GetDateFormatEx(null(), 1, &t, null(), b.as_mut_ptr(), 80, null());
        if n < 1 || m < 1 {
            return format!(
                "{:02}:{:02} {:02}.{:02}.{}",
                t.hour, t.minute, t.day, t.month, t.year
            );
        }
        format!(
            "{} {}",
            String::from_utf16_lossy(&a[..n as usize - 1]),
            String::from_utf16_lossy(&b[..m as usize - 1])
        )
    }
}
pub fn pick_file(
    h: H,
    save: bool,
    existing: Option<&Path>,
    ru: bool,
    markdown: bool,
    image: bool,
) -> Option<PathBuf> {
    unsafe {
        let mut f: OpenFile = zeroed();
        let mut names = vec![0u16; 32768];
        let filters = wide(if image && ru {
            "Изображения\0*.png;*.jpg;*.gif;*.jpeg;*.webp;*.bmp\0Все файлы (*.*)\0*.*\0"
        } else if image {
            "Images\0*.png;*.jpg;*.gif;*.jpeg;*.webp;*.bmp\0All files (*.*)\0*.*\0"
        } else if ru {
            "Текстовые документы (*.txt)\0*.txt\0Markdown (*.md)\0*.md;*.markdown\0Все файлы (*.*)\0*.*\0"
        } else {
            "Text documents (*.txt)\0*.txt\0Markdown (*.md)\0*.md;*.markdown\0All files (*.*)\0*.*\0"
        });
        let ext = wide(if markdown { "md" } else { "txt" });
        if let Some(path) = existing {
            use std::os::windows::ffi::OsStrExt;
            for (a, c) in names[..32767]
                .iter_mut()
                .zip(path.as_os_str().encode_wide())
            {
                *a = c;
            }
        }
        f.size = size_of::<OpenFile>() as _;
        f.owner = h;
        f.filter = filters.as_ptr();
        f.index = if image {
            1
        } else if markdown {
            2
        } else if save {
            1
        } else {
            3
        };
        f.file = names.as_mut_ptr();
        f.max = names.len() as _;
        f.flags = 0x80000 | 0x800000 | 0x8 | 0x4 | 0x800 | if save { 0 } else { 0x1000 };
        if save {
            f.def_ext = ext.as_ptr()
        }
        let ok = if save {
            common(b"GetSaveFileNameW\0", &mut f)
        } else {
            common(b"GetOpenFileNameW\0", &mut f)
        };
        if ok == 0 {
            return None;
        }
        let n = names.iter().position(|&c| c == 0)?;
        Some(PathBuf::from(std::ffi::OsString::from_wide(&names[..n])))
    }
}
pub fn log_font(name: &str, pixels: i32, bold: bool, italic: bool) -> LogFont {
    unsafe {
        let mut lf: LogFont = zeroed();
        lf.height = -pixels;
        lf.weight = if bold { 700 } else { 400 };
        lf.italic = italic as u8;
        lf.charset = 1;
        lf.quality = 5;
        for (c, x) in lf.face[..31].iter_mut().zip(name.encode_utf16()) {
            *c = x
        }
        lf
    }
}
pub fn pick_font(h: H, mut lf: LogFont) -> Option<(String, i32, bool, bool)> {
    unsafe {
        let mut f: ChooseFont = zeroed();
        f.size = size_of::<ChooseFont>() as _;
        f.owner = h;
        f.font = &mut lf;
        f.flags = 1 | 0x40 | 0x2000 | 0x20000 | 0x1000000;
        f.min = 6;
        f.max = 96;
        if common(b"ChooseFontW\0", &mut f) == 0 {
            return None;
        }
        let n = lf
            .face
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(lf.face.len());
        Some((
            String::from_utf16_lossy(&lf.face[..n]),
            (f.point / 10).clamp(6, 96),
            lf.weight >= 600,
            lf.italic != 0,
        ))
    }
}
pub fn monitor(p: Point) -> Rc {
    unsafe {
        let mut m: MonitorInfo = zeroed();
        m.size = size_of::<MonitorInfo>() as _;
        GetMonitorInfoW(MonitorFromPoint(p, 2), &mut m);
        m.work
    }
}
pub fn app_icon() -> H {
    unsafe { LoadImageW(GetModuleHandleW(null()), 1usize as _, 1, 0, 0, 0x40) }
}
use std::sync::OnceLock;
pub(crate) fn dll(name: &str) -> usize {
    unsafe { LoadLibraryExW(wide(name).as_ptr(), NIL, 0x800) as _ }
}
pub(crate) fn function(l: usize, name: &'static [u8]) -> H {
    if l == 0 {
        return NIL;
    }
    unsafe { GetProcAddress(l as H, name.as_ptr()) }
}
pub fn dwm(h: H, attr: u32, v: i32) -> bool {
    unsafe {
        static D: OnceLock<usize> = OnceLock::new();
        let p = function(
            *D.get_or_init(|| dll("dwmapi.dll")),
            b"DwmSetWindowAttribute\0",
        );
        if p.is_null() {
            return false;
        }
        let call: unsafe extern "system" fn(H, u32, *const i32, u32) -> i32 =
            std::mem::transmute(p);
        call(h, attr, &v, 4) >= 0
    }
}
pub fn extend(h: H, top: i32, bottom: i32) -> bool {
    unsafe {
        static D: OnceLock<usize> = OnceLock::new();
        let p = function(
            *D.get_or_init(|| dll("dwmapi.dll")),
            b"DwmExtendFrameIntoClientArea\0",
        );
        if p.is_null() {
            return false;
        }
        let call: unsafe extern "system" fn(H, *const i32) -> i32 = std::mem::transmute(p);
        // The documented negative margins opt into DWM's full-client surface.
        let margins = if top < 0 {
            [-1; 4]
        } else {
            [0, 0, top, bottom]
        };
        call(h, margins.as_ptr()) >= 0
    }
}
pub fn dark_control(h: H, dark: bool) {
    unsafe {
        static T: OnceLock<usize> = OnceLock::new();
        let p = function(*T.get_or_init(|| dll("uxtheme.dll")), b"SetWindowTheme\0");
        if !p.is_null() {
            let call: unsafe extern "system" fn(H, *const u16, *const u16) -> i32 =
                std::mem::transmute(p);
            call(
                h,
                wide(if dark {
                    "DarkMode_Explorer"
                } else {
                    "Explorer"
                })
                .as_ptr(),
                null(),
            );
        }
    }
}
pub fn native_menu(h: H, p: Point) {
    unsafe {
        let m = GetSystemMenu(h, 0);
        if !m.is_null() {
            let cmd = TrackPopupMenu(m, 0x100 | 2, p.x, p.y, 0, h, null());
            if cmd > 0 {
                post(h, WM_SYSCOMMAND, cmd as _, 0)
            }
        }
    }
}

// Keep the shell/common dialog DLLs out of the edit-only startup path. Restrict
// our explicit DLL loads to System32; the symbol/ABI is fixed at each callsite.
pub unsafe fn common<T>(symbol: &'static [u8], p: *mut T) -> i32 {
    static MOD: OnceLock<usize> = OnceLock::new();
    let q = function(*MOD.get_or_init(|| dll("comdlg32.dll")), symbol);
    if q.is_null() {
        return 0;
    }
    let call: unsafe extern "system" fn(*mut T) -> i32 = std::mem::transmute(q);
    call(p)
}
fn shell_api(symbol: &'static [u8]) -> H {
    static MOD: OnceLock<usize> = OnceLock::new();
    function(*MOD.get_or_init(|| dll("shell32.dll")), symbol)
}
pub unsafe fn drag_file(drop: H, i: u32, file: *mut u16, c: u32) -> u32 {
    let q = shell_api(b"DragQueryFileW\0");
    if q.is_null() {
        return 0;
    }
    let call: unsafe extern "system" fn(H, u32, *mut u16, u32) -> u32 = std::mem::transmute(q);
    call(drop, i, file, c)
}
pub unsafe fn drag_finish(drop: H) {
    let q = shell_api(b"DragFinish\0");
    if !q.is_null() {
        let call: unsafe extern "system" fn(H) = std::mem::transmute(q);
        call(drop)
    }
}
