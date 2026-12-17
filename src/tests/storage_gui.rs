//! Shared isolated Win32 harness for the optional folio integration tests.
use super::storage::{Session, SessionStore};
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::null,
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) type Hwnd = isize;
#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
    fn GetWindowThreadProcessId(window: Hwnd, pid: *mut u32) -> u32;
    fn GetDlgCtrlID(window: Hwnd) -> i32;
    fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
    fn SendMessageTimeoutW(
        window: Hwnd,
        message: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        out: *mut usize,
    ) -> isize;
    fn IsWindowVisible(window: Hwnd) -> i32;
    fn GetWindowTextW(window: Hwnd, text: *mut u16, size: i32) -> i32;
    fn WaitForInputIdle(process: std::os::windows::io::RawHandle, ms: u32) -> u32;
    fn PostMessageW(window: Hwnd, message: u32, w: usize, l: isize) -> i32;
}
const WM_COMMAND: u32 = 0x111;
const WM_CLOSE: u32 = 0x10;
pub(super) const NEW: usize = 40001;
pub(super) const NEXT: usize = 40002;
pub(super) const PREVIOUS: usize = 40003;
pub(super) const SAVE: usize = 40004;
const SHORT: Duration = Duration::from_millis(12);
const DEADLINE: Duration = Duration::from_secs(10);

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn belongs_to(window: Hwnd, pid: u32) -> bool {
    let mut owner = 0;
    window != 0 && unsafe { GetWindowThreadProcessId(window, &mut owner) } != 0 && owner == pid
}

pub(super) struct TestChild {
    process: Child,
    pub(super) main: Hwnd,
}
impl TestChild {
    pub(super) fn handle(&self) -> std::os::windows::io::RawHandle {
        use std::os::windows::io::AsRawHandle;
        self.process.as_raw_handle()
    }
    pub(super) fn launch(exe: &Path, dir: &Path, paths: &[&Path]) -> Self {
        Self::instance(exe, dir, paths, false)
    }
    pub(super) fn instance(exe: &Path, dir: &Path, paths: &[&Path], secondary: bool) -> Self {
        let mut cmd = Command::new(exe);
        if secondary {
            cmd.arg("--new-window");
        }
        let process = cmd
            .current_dir(dir)
            .env("FOLIO_PROFILE", dir)
            .args(paths)
            .show_window(0) // SW_HIDE in this child's STARTUPINFO.
            .spawn()
            .expect("start the dedicated test executable");
        let mut child = Self { process, main: 0 };
        // An EDIT can exist before the main window starts pumping messages.
        // Wait for startup, not an arbitrary sleep or a retry of a command.
        assert_eq!(
            unsafe { WaitForInputIdle(child.handle(), DEADLINE.as_millis() as u32) },
            0,
            "input queue did not become ready"
        );
        let class = wide(if secondary {
            "folio.Secondary.v1"
        } else {
            "folio.Window.v1"
        });
        let last_file = paths
            .last()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy());
        let now = Instant::now();
        loop {
            assert!(
                now.elapsed() < DEADLINE,
                "No matching ready test window appeared"
            );
            assert!(
                child.process.try_wait().unwrap().is_none(),
                "Test application exited early"
            );
            let mut h = 0;
            loop {
                h = unsafe { FindWindowExW(0, h, class.as_ptr(), null()) };
                if h == 0 {
                    break;
                }
                if belongs_to(h, child.process.id()) {
                    child.main = h;
                    // The input queue may already be ready while an explicit
                    // argv document is still being read in the new background path.
                    let file_ready = last_file.as_ref().is_none_or(|name| {
                        let mut caption = [0u16; 768];
                        let n = unsafe {
                            GetWindowTextW(h, caption.as_mut_ptr(), caption.len() as i32)
                        };
                        n > 0 && String::from_utf16_lossy(&caption[..n as usize]).contains(&**name)
                    });
                    if file_ready && child.active() != 0 {
                        assert_eq!(
                            unsafe { IsWindowVisible(h) },
                            0,
                            "Test window unexpectedly shown"
                        );
                        return child;
                    }
                    break;
                }
            }
            sleep(SHORT);
        }
    }
    pub(super) fn active(&self) -> Hwnd {
        let simple = self.active_class("EDIT");
        if simple != 0 {
            simple
        } else {
            self.active_class("RICHEDIT50W")
        }
    }
    pub(super) fn active_class(&self, class: &str) -> Hwnd {
        assert!(
            belongs_to(self.main, self.process.id()),
            "Test window closed"
        );
        let class = wide(class);
        let mut h = 0;
        loop {
            h = unsafe { FindWindowExW(self.main, h, class.as_ptr(), null()) };
            if h == 0 {
                return 0;
            }
            if belongs_to(h, self.process.id())
                && unsafe { GetDlgCtrlID(h) } == 100
                && unsafe { GetWindowLongPtrW(h, -16) } & 0x10000000 != 0
            {
                return h;
            }
        }
    }
    pub(super) fn child(&self, parent: Hwnd, class: &str, id: i32) -> Hwnd {
        assert!(belongs_to(parent, self.process.id()));
        let class = wide(class);
        let mut h = 0;
        loop {
            h = unsafe { FindWindowExW(parent, h, class.as_ptr(), null()) };
            assert_ne!(h, 0, "No child with ID {id}");
            if belongs_to(h, self.process.id()) && unsafe { GetDlgCtrlID(h) } == id {
                return h;
            }
        }
    }
    pub(super) fn set_input(&self, h: Hwnd, value: &str) {
        let input = wide(value);
        assert_ne!(self.send(h, 0x000c, 0, input.as_ptr() as isize), 0); // WM_SETTEXT
        assert_eq!(self.read(h), value);
    }
    #[track_caller]
    pub(super) fn send(&self, h: Hwnd, msg: u32, w: usize, l: isize) -> usize {
        assert!(
            belongs_to(h, self.process.id()),
            "Refusing to message a different process"
        );
        let mut result = 0;
        assert_ne!(
            unsafe { SendMessageTimeoutW(h, msg, w, l, 3, 3000, &mut result) },
            0,
            "Message {msg:#x} timed out"
        );
        result
    }
    pub(super) fn command(&self, id: usize) {
        self.send(self.main, WM_COMMAND, id, 0);
    }
    pub(super) fn read(&self, h: Hwnd) -> String {
        let len = self.send(h, 0x000e, 0, 0); // WM_GETTEXTLENGTH
        assert!(len < 1_000_000, "Unexpectedly large test document");
        let mut v = vec![0u16; len + 1];
        let n = self.send(h, 0x000d, v.len(), v.as_mut_ptr() as isize);
        String::from_utf16(&v[..n]).expect("real EDIT must contain valid UTF-16")
    }
    #[track_caller]
    pub(super) fn expect(&self, text: &str) -> Hwnd {
        let now = Instant::now();
        // On a clean reload the editor HWND may be replaced between any two
        // messages. Read the entire expected value in a single bounded call,
        // allowing one extra code unit so that prefixes cannot be mistaken for matches.
        let expected: Vec<_> = text.encode_utf16().collect();
        let mut buffer = vec![0u16; expected.len() + 2];
        loop {
            let h = self.active();
            if belongs_to(h, self.process.id()) {
                let mut n = 0;
                let read = unsafe {
                    SendMessageTimeoutW(
                        h,
                        0x000d,
                        buffer.len(),
                        buffer.as_mut_ptr() as isize,
                        3,
                        1000,
                        &mut n,
                    )
                };
                if read != 0 && n == expected.len() && buffer[..n] == expected && self.active() == h
                {
                    return h;
                }
            }
            assert!(
                now.elapsed() < Duration::from_secs(2),
                "Unexpected active tab (expected length {})",
                text.len()
            );
            sleep(SHORT);
        }
    }
    #[track_caller]
    pub(super) fn replace(&self, before: &str, after: &str) -> Hwnd {
        let h = self.expect(before);
        self.send(h, 0xb1, 0, -1); // EM_SETSEL
        let new = wide(after);
        self.send(h, 0xc2, 1, new.as_ptr() as isize); // EM_REPLACESEL
        self.expect(after)
    }
    pub(super) fn close(mut self) {
        assert!(belongs_to(self.main, self.process.id()));
        assert_ne!(unsafe { PostMessageW(self.main, WM_CLOSE, 0, 0) }, 0);
        let now = Instant::now();
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert!(status.success(), "Nonzero exit code: {status}");
                return;
            }
            assert!(now.elapsed() < DEADLINE, "WM_CLOSE did not exit");
            sleep(SHORT);
        }
    }
}
impl Drop for TestChild {
    fn drop(&mut self) {
        // Only this spawned instance, owning exclusively the test profile.
        if let Ok(None) = self.process.try_wait() {
            if belongs_to(self.main, self.process.id()) {
                unsafe {
                    PostMessageW(self.main, WM_CLOSE, 0, 0);
                }
                for _ in 0..20 {
                    if let Ok(Some(_)) = self.process.try_wait() {
                        return;
                    }
                    sleep(SHORT);
                }
            }
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

pub(super) struct Profile(pub(super) PathBuf);
impl Profile {
    pub(super) fn create() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("folio-app-{}-{stamp}", std::process::id()));
        assert!(dir.is_absolute());
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    pub(super) fn paths(&self) -> (PathBuf, PathBuf) {
        let a = self.0.join("первый файл.txt");
        let b = self.0.join("🍏 second.txt");
        fs::write(&a, "First\nfile").unwrap();
        fs::write(&b, "Original\n").unwrap();
        (a, b)
    }
    pub(super) fn restore(&self) -> Session {
        SessionStore::acquire(&self.0).unwrap().load().unwrap()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        for name in [
            "первый файл.txt",
            "🍏 second.txt",
            "removed.txt",
            "Разметка 🍏.md",
            "session-v1.bin",
            "session.lock",
            "settings.ini",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let extra = self.0.join("window-1");
        for name in ["session-v1.bin", "session.lock", "settings.ini", "pending"] {
            let _ = fs::remove_file(extra.join(name));
        }
        let _ = fs::remove_dir(extra);
        let _ = fs::remove_dir(&self.0);
    }
}
