//! One compositor wakeup per display tick. No worker is kept in idle windows.
use crate::win::*;
use std::{
    ptr::null,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};
pub const FRAME: u32 = 0x80d2;
pub const WATCH: usize = 0x52534e50;
// No wait on the UI thread. Queue at most one notification per compositor
// signal, and only while an active animation owns this token.
pub struct Clock {
    id: usize,
    pending: Arc<AtomicBool>,
    pub hwnd: H,
}
impl Clock {
    pub fn ready(&self, id: usize) -> bool {
        if id != self.id {
            return false;
        }
        self.pending.store(false, Ordering::Release);
        true
    }
    pub fn start(h: H) -> Option<Self> {
        static SERIAL: AtomicUsize = AtomicUsize::new(1);
        static WAIT: OnceLock<usize> = OnceLock::new();
        let id = SERIAL.fetch_add(1, Ordering::Relaxed);
        let pending = Arc::new(AtomicBool::new(false));
        let weak = Arc::downgrade(&pending);
        let hwnd = h as usize;
        let thread = unsafe { GetWindowThreadProcessId(h, std::ptr::null_mut()) };
        // A low-rate watchdog is also the fallback if the compositor is
        // unavailable (remote/locked desktop). It is killed on every exit.
        if unsafe { SetTimer(h, WATCH, 64, NIL) } == 0 {
            return None;
        }
        let started = std::thread::Builder::new()
            .name("folio-frame".into())
            .spawn(move || unsafe {
                let addr = *WAIT.get_or_init(|| {
                    let dll = LoadLibraryExW(wide("dcomp.dll").as_ptr(), NIL, 0x800);
                    if dll.is_null() {
                        0
                    } else {
                        GetProcAddress(dll, b"DCompositionWaitForCompositorClock\0".as_ptr())
                            as usize
                    }
                });
                type Wait = unsafe extern "system" fn(u32, *const H, u32) -> u32;
                let pulse = (addr != 0).then(|| std::mem::transmute::<usize, Wait>(addr));
                while weak.strong_count() != 0 {
                    let before = Instant::now();
                    let ok = pulse.is_some_and(|f| f(0, null(), 32) == 0);
                    if !ok || before.elapsed() < Duration::from_micros(500) {
                        std::thread::sleep(Duration::from_millis(7));
                    }
                    let Some(flag) = weak.upgrade() else { break };
                    if flag.swap(true, Ordering::AcqRel) {
                        continue;
                    }
                    let h = hwnd as H;
                    if GetWindowThreadProcessId(h, std::ptr::null_mut()) != thread
                        || PostMessageW(h, FRAME, id, 0) == 0
                    {
                        break;
                    }
                }
            })
            .is_ok();
        if !started {
            unsafe {
                SetTimer(h, WATCH, 12, NIL);
            }
        }
        Some(Self {
            id,
            pending,
            hwnd: h,
        })
    }
}
impl Drop for Clock {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, WATCH);
        }
    }
}
