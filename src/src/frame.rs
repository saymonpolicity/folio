//! One owner for the caption: DWM when nonclient rendering is enabled,
//! otherwise the in-process fallback. A matte hover used to conceal that
//! Windows already drew a second set of glyphs behind our transparent strip.
use crate::{events, win::*};
use std::{cell::Cell, sync::OnceLock};
type DwmProc = unsafe extern "system" fn(H, u32, usize, isize, *mut isize) -> i32;
type GetAttr = unsafe extern "system" fn(H, u32, *mut std::ffi::c_void, u32) -> i32;
struct Api {
    route: DwmProc,
    attr: GetAttr,
}
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let module = dll("dwmapi.dll");
        let route = function(module, b"DwmDefWindowProc\0");
        let attr = function(module, b"DwmGetWindowAttribute\0");
        if route.is_null() || attr.is_null() {
            return None;
        }
        Some(Api {
            route: std::mem::transmute::<H, DwmProc>(route),
            attr: std::mem::transmute::<H, GetAttr>(attr),
        })
    })
    .as_ref()
}
pub fn bounds(h: H) -> Option<Rc> {
    let api = api()?;
    let mut r = Rc::default();
    (unsafe { (api.attr)(h, 9, (&mut r as *mut Rc).cast(), 16) } >= 0 && r.w() > 0 && r.h() > 0)
        .then_some(r)
}
// One top level per UI thread. Popup and dialog classes never enter here.
thread_local! {
    static NATIVE:Cell<H>=const{Cell::new(NIL)};
    static INSET:Cell<i32>=const{Cell::new(0)};
    static CAP_HEIGHT:Cell<i32>=const{Cell::new(0)};
    static ZOOMED:Cell<bool>=const{Cell::new(false)};
    static QUEUED:Cell<bool>=const{Cell::new(false)};
}
pub fn native(h: H) -> bool {
    !h.is_null() && NATIVE.get() == h
}
pub fn inset(h: H) -> i32 {
    if native(h) {
        INSET.get()
    } else {
        0
    }
}
pub fn top_inset(h: H) -> i32 {
    unsafe {
        if native(h) && IsZoomed(h) != 0 {
            let dpi = GetDpiForWindow(h).max(96);
            GetSystemMetricsForDpi(33, dpi) + GetSystemMetricsForDpi(92, dpi)
        } else {
            0
        }
    }
}
unsafe fn choose(h: H) {
    let mut enabled = 0i32;
    let ok = api()
        .is_some_and(|a| (a.attr)(h, 1, (&mut enabled as *mut i32).cast(), 4) >= 0 && enabled != 0);
    NATIVE.set(if ok { h } else { NIL });
    INSET.set(0);
    CAP_HEIGHT.set(0);
    ZOOMED.set(IsZoomed(h) != 0);
    QUEUED.set(false);
}
// Shell drag-to-restore can leave maximized nonclient metrics in the old
// layout. Reapply the frame once after the transition, not per WM_MOVING.
// Never force a size, position or clipping region: DWM owns snap and corners.
unsafe fn queue_frame(h: H) {
    if IsIconic(h) == 0 && !QUEUED.get() && PostMessageW(h, WM_FRAME_READY, 0, 0) != 0 {
        QUEUED.set(true);
    }
}
unsafe fn observe_zoom(h: H) {
    if IsIconic(h) == 0 {
        let current = IsZoomed(h) != 0;
        if ZOOMED.replace(current) && !current {
            queue_frame(h);
        }
    }
}
unsafe fn measure(h: H) {
    let Some(a) = api() else { return };
    let mut r = Rc::default();
    let mut border = Rc::default();
    if IsIconic(h) == 0
        && (a.attr)(h, 5, (&mut r as *mut Rc).cast(), 16) >= 0
        && r.w() > 0
        && r.h() > 0
        && GetWindowRect(h, &mut border) != 0
    {
        let mut origin = Point::default();
        ClientToScreen(h, &mut origin);
        let width = origin.x + client(h).r - border.l - r.l;
        if width > 0 && width <= px(210, GetDpiForWindow(h).max(96)) {
            INSET.set(width);
            CAP_HEIGHT.set(r.h())
        }
    }
}
pub unsafe extern "system" fn proc(h: H, m: u32, w: usize, l: isize) -> isize {
    match m {
        1 | 0x31e => choose(h), // WM_CREATE / WM_DWMCOMPOSITIONCHANGED
        0x82 => {
            if native(h) {
                NATIVE.set(NIL);
                INSET.set(0);
            }
        }
        _ => {}
    }
    if native(h) {
        match m {
            WM_NCCALCSIZE if l != 0 => {
                // For w=0, l is RECT; for w!=0 it starts with the first
                // RECT in NCCALCSIZE_PARAMS. Both need the same borders.
                // Keep Windows' invisible resize border on the sides and
                // bottom. Treating the whole window as the client exposes
                // eight extra pixels to the right of Close at 125%.
                let top = (*(l as *const Rc)).t;
                DefWindowProcW(h, m, w, l);
                // Keep the top flush with the raw window. A nonzero inset here
                // disables DWM hit testing after maximize; pad our content instead.
                (*(l as *mut Rc)).t = top;
                return 0;
            }
            WM_SIZE | 0x18 => {
                observe_zoom(h);
                measure(h);
            }
            0x47 => {
                // WM_WINDOWPOSCHANGED; allow DefWindowProc to emit WM_SIZE.
                let done = events::proc(h, m, w, l);
                observe_zoom(h);
                return done;
            }
            0x232 | 0x2e0 => {
                // WM_EXITSIZEMOVE / WM_DPICHANGED
                let done = events::proc(h, m, w, l);
                queue_frame(h);
                return done;
            }
            WM_FRAME_READY => {
                if !QUEUED.replace(false) || IsIconic(h) != 0 {
                    return 0;
                }
                INSET.set(0);
                CAP_HEIGHT.set(0);
                // SWP_FRAMECHANGED | NOOWNERZORDER | NOACTIVATE | NOZORDER |
                // NOMOVE | NOSIZE. No modal loop and no capture of the cursor.
                SetWindowPos(h, NIL, 0, 0, 0, 0, 0x237);
                dwm(h, 33, 2); // DWMWCP_ROUND respects snap and maximize policy.
                measure(h);
            }
            WM_NCHITTEST | 0xa0..=0xad | 0x2a2 => {
                // WM_NCMOUSELEAVE must reach DWM or the close button
                // can remain red when the pointer exits the HWND.
                let mut result = 0;
                let handled = (api().unwrap().route)(h, m, w, l, &mut result) != 0;
                if m == WM_NCHITTEST {
                    if handled && matches!(result, 8 | 9 | 20) {
                        return result;
                    }
                    // Windows 11 may return HTNOWHERE for a maximized
                    // extended frame while still drawing its caption buttons.
                    // Keep the three native HT codes through the outermost
                    // pixel; Windows still owns their actual painting and clicks.
                    if IsZoomed(h) != 0 {
                        let mut p = Point { x: x(l), y: y(l) };
                        ScreenToClient(h, &mut p);
                        let dpi = GetDpiForWindow(h).max(96);
                        p.y -= top_inset(h);
                        let depth = CAP_HEIGHT.get();
                        let height = if depth > 0 { depth } else { px(30, dpi) };
                        let offset = client(h).r - 1 - p.x;
                        if (0..height).contains(&p.y) && offset >= 0 {
                            let slot = px(46, dpi);
                            match offset / slot {
                                0 => return 20,
                                1 => return 9,
                                2 => return 8,
                                _ => {}
                            }
                        }
                    }
                    let custom = events::proc(h, m, w, l);
                    if matches!(custom, 1 | 9) {
                        let mut p = Point { x: x(l), y: y(l) };
                        ScreenToClient(h, &mut p);
                        let dpi = GetDpiForWindow(h).max(96);
                        if p.y < top_inset(h) + px(40, dpi)
                            && p.x >= client(h).r - INSET.get().max(3 * px(46, dpi))
                        {
                            // The blank strip under a native button is drag
                            // area. Never arm an invisible custom control.
                            return 2;
                        }
                    }
                    return custom;
                }
                if handled {
                    return result;
                }
                if matches!(w, 8 | 9 | 20) && m != 0x2a2 {
                    return DefWindowProcW(h, m, w, l);
                }
            }
            _ => {}
        }
    }
    events::proc(h, m, w, l)
}
