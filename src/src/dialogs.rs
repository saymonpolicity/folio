//! Dialogs and device-dependent printing; no printer is touched until requested.
use crate::win::*;
pub mod save_prompt;
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::null,
};
#[link(name = "user32")]
extern "system" {
    fn EnableWindow(hwnd: H, enabled: i32) -> i32;
    fn IsDialogMessageW(hwnd: H, msg: *mut Msg) -> i32;
}
#[repr(C)]
struct Pd {
    size: u32,
    owner: H,
    dev: H,
    names: H,
    dc: H,
    flags: u32,
    from: u16,
    to: u16,
    min: u16,
    max: u16,
    copies: u16,
    extra: [usize; 8],
}
#[repr(C)]
struct Ps {
    size: u32,
    owner: H,
    dev: H,
    names: H,
    flags: u32,
    paper: Point,
    min: Rc,
    margin: Rc,
    extra: [usize; 6],
}
#[repr(C)]
struct Di {
    size: i32,
    name: *const u16,
    out: *const u16,
    ty: *const u16,
    flags: u32,
}

#[link(name = "gdi32")]
extern "system" {
    fn StartDocW(h: H, d: *const Di) -> i32;
    fn StartPage(h: H) -> i32;
    fn EndPage(h: H) -> i32;
    fn EndDoc(h: H) -> i32;
    fn AbortDoc(h: H) -> i32;
    fn TextOutW(h: H, x: i32, y: i32, s: *const u16, n: i32) -> i32;
    fn GetTextExtentExPointW(
        h: H,
        s: *const u16,
        n: i32,
        w: i32,
        fit: *mut i32,
        dx: *mut i32,
        size: *mut Point,
    ) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalFree(h: H) -> H;
}
pub struct Printer {
    pub margin: Rc,
    dev: H,
    names: H,
}
impl Default for Printer {
    fn default() -> Self {
        Self {
            margin: Rc {
                l: 2000,
                t: 2000,
                r: 2000,
                b: 2000,
            },
            dev: NIL,
            names: NIL,
        }
    }
}
impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            if !self.dev.is_null() {
                GlobalFree(self.dev);
            }
            if !self.names.is_null() {
                GlobalFree(self.names);
            }
        }
    }
}
impl Printer {
    pub fn setup(&mut self, h: H) {
        unsafe {
            let mut p: Ps = zeroed();
            p.size = size_of::<Ps>() as _;
            p.owner = h;
            p.dev = self.dev;
            p.names = self.names;
            p.flags = 0x0a;
            p.margin = self.margin;
            let ok = common(b"PageSetupDlgW\0", &mut p);
            self.dev = p.dev;
            self.names = p.names;
            if ok != 0 {
                self.margin = p.margin
            }
        }
    }
    pub fn run(
        &mut self,
        h: H,
        title: &str,
        doc: &str,
        face: &str,
        size: i32,
        bold: bool,
        italic: bool,
        ru: bool,
    ) {
        unsafe {
            let mut p: Pd = zeroed();
            p.size = size_of::<Pd>() as _;
            p.owner = h;
            p.dev = self.dev;
            p.names = self.names;
            p.from = 1;
            p.to = 65535;
            p.min = 1;
            p.max = 65535;
            p.copies = 1;
            p.flags = 0x00000100 | 0x00000004 | 0x00000008 | 0x00040000 | 0x00100000;
            let ok = common(b"PrintDlgW\0", &mut p);
            self.dev = p.dev;
            self.names = p.names;
            if ok == 0 || p.dc.is_null() {
                return;
            }
            let dc = p.dc;
            let xd = GetDeviceCaps(dc, 88);
            let yd = GetDeviceCaps(dc, 90);
            let mg = self.margin;
            let x = (mg.l * xd / 2540 - GetDeviceCaps(dc, 112)).max(0);
            let y = (mg.t * yd / 2540 - GetDeviceCaps(dc, 113)).max(0);
            let right = (GetDeviceCaps(dc, 110) - GetDeviceCaps(dc, 112) - mg.r * xd / 2540)
                .min(GetDeviceCaps(dc, 8));
            let bottom = (GetDeviceCaps(dc, 111) - GetDeviceCaps(dc, 113) - mg.b * yd / 2540)
                .min(GetDeviceCaps(dc, 10));
            let font = CreateFontIndirectW(&log_font(face, size * yd / 72, bold, italic));
            let prev = SelectObject(dc, font);
            let dy = (size * yd * 13 / 720).max(1);
            let mut fail = right <= x || bottom - y < dy;
            if !fail {
                let name = wide(title);
                let di = Di {
                    size: size_of::<Di>() as _,
                    name: name.as_ptr(),
                    out: null(),
                    ty: null(),
                    flags: 0,
                };
                fail = StartDocW(dc, &di) <= 0;
            }
            if !fail {
                let mut page = false;
                let mut cy = y;
                'lines: for line in doc.split("\r\n") {
                    let chars = line
                        .replace('\t', "    ")
                        .encode_utf16()
                        .collect::<Vec<_>>();
                    let mut start = 0;
                    loop {
                        if !page {
                            if StartPage(dc) <= 0 {
                                fail = true;
                                break 'lines;
                            }
                            SelectObject(dc, font);
                            page = true;
                            cy = y
                        }
                        let n = (chars.len() - start).min(16384) as i32;
                        if n > 0 {
                            let mut fit = 0;
                            let mut extent = Point::default();
                            let ptr = chars[start..].as_ptr();
                            if GetTextExtentExPointW(
                                dc,
                                ptr,
                                n,
                                right - x,
                                &mut fit,
                                std::ptr::null_mut(),
                                &mut extent,
                            ) == 0
                                || fit <= 0
                            {
                                fail = true;
                                break 'lines;
                            }
                            if fit < n
                                && (0xd800..=0xdbff).contains(&chars[start + fit as usize - 1])
                            {
                                fit -= 1;
                            }
                            if fit == 0 || TextOutW(dc, x, cy, ptr, fit) == 0 {
                                fail = true;
                                break 'lines;
                            }
                            start += fit as usize;
                        }
                        cy += dy;
                        if cy + dy > bottom {
                            if EndPage(dc) <= 0 {
                                fail = true;
                                break 'lines;
                            }
                            page = false
                        }
                        if start >= chars.len() {
                            break;
                        }
                    }
                }
                if !fail && page && EndPage(dc) <= 0 {
                    fail = true
                }
                if fail {
                    AbortDoc(dc);
                } else if EndDoc(dc) <= 0 {
                    fail = true
                }
            }
            SelectObject(dc, prev);
            DeleteObject(font);
            DeleteDC(dc);
            if fail {
                error(
                    h,
                    if ru {
                        "Не удалось напечатать документ. Проверьте принтер и поля страницы."
                    } else {
                        "Printing failed. Check the printer and page margins."
                    },
                )
            }
        }
    }
}
thread_local! {static FIELD:Cell<H>=const{Cell::new(NIL)};static RESULT:RefCell<Option<String>>=const{RefCell::new(None)};static COLORS:Cell<(H,u32,u32)>=const{Cell::new((NIL,0,0))};}
pub unsafe extern "system" fn prompt_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_COMMAND if matches!(w & 0xffff, 1 | 2) => {
            if w & 0xffff == 1 {
                RESULT.with(|r| *r.borrow_mut() = Some(FIELD.with(|f| text(f.get()))))
            }
            DestroyWindow(h);
            0
        }
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_ERASEBKGND => {
            COLORS.with(|s| FillRect(w as _, &client(h), s.get().0));
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let (b, bg, fg) = COLORS.with(|s| s.get());
            SetBkColor(w as _, bg);
            SetTextColor(w as _, fg);
            b as _
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub fn input(
    owner: H,
    title: &str,
    caption: &str,
    initial: &str,
    num: bool,
    dark: bool,
    ru: bool,
) -> Option<String> {
    unsafe {
        let dpi = GetDpiForWindow(owner);
        let d = |v| px(v, dpi);
        let o = window(owner);
        let x = o.l + (o.w() - d(390)) / 2;
        let y = o.t + (o.h() - d(194)) / 2;
        let bg = if dark { 0x242424 } else { 0xf8f8f8 };
        let fg = if dark { 0xf9f9f9 } else { 0x1b1b1b };
        let br = CreateSolidBrush(bg);
        COLORS.with(|c| c.set((br, bg, fg)));
        RESULT.with(|r| r.borrow_mut().take());
        let h = create(
            0x10001,
            DIALOG,
            title,
            WS_POPUP | 0x00c80000,
            Rc {
                l: x,
                t: y,
                r: x + d(390),
                b: y + d(194),
            },
            owner,
            0,
        );
        if h.is_null() {
            DeleteObject(br);
            return None;
        }
        dwm(h, 20, dark as i32);
        let font = CreateFontIndirectW(&log_font("Segoe UI Variable Text", d(14), false, false));
        let child = |class: &str, t: &str, style: u32, x, y, w, ht, id| {
            let q = create(
                if class == "EDIT" { 0x200 } else { 0 },
                class,
                t,
                WS_CHILD | WS_VISIBLE | style,
                Rc {
                    l: d(x),
                    t: d(y),
                    r: d(x + w),
                    b: d(y + ht),
                },
                h,
                id,
            );
            send(q, WM_SETFONT, font as _, 1);
            dark_control(q, dark);
            q
        };
        child("STATIC", caption, 0, 16, 15, 344, 22, 100);
        let edit = child(
            "EDIT",
            initial,
            0x10080 | if num { 0x2000 } else { 0 },
            16,
            41,
            341,
            30,
            101,
        );
        child("BUTTON", "OK", 0x10001, 151, 96, 98, 32, 1);
        child(
            "BUTTON",
            if ru { "Отмена" } else { "Cancel" },
            0x10000,
            258,
            96,
            99,
            32,
            2,
        );
        FIELD.with(|f| f.set(edit));
        EnableWindow(owner, 0);
        ShowWindow(h, 5);
        focus(edit);
        send(edit, EM_SETSEL, 0, -1);
        let mut m: Msg = zeroed();
        while IsWindow(h) != 0 {
            let v = GetMessageW(&mut m, NIL, 0, 0);
            if v <= 0 {
                if v == 0 {
                    PostQuitMessage(m.w as i32)
                }
                break;
            }
            if m.id == WM_KEYDOWN && matches!(m.w, 13 | 27) {
                send(h, WM_COMMAND, if m.w == 13 { 1 } else { 2 }, 0);
                continue;
            }
            if IsDialogMessageW(h, &mut m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        EnableWindow(owner, 1);
        SetForegroundWindow(owner);
        DeleteObject(font);
        DeleteObject(br);
        FIELD.with(|f| f.set(NIL));
        RESULT.with(|r| r.borrow_mut().take())
    }
}
