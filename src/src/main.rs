#![windows_subsystem = "windows"]
#![allow(clashing_extern_declarations)]
mod app;
mod commands;
mod dialogs;
mod editing;
mod events;
mod formatted;
mod frame;
mod frame_clock;
mod locale;
mod open_request;
mod popup;
mod proofing;
mod reconcile;
mod rich;
mod search;
mod settings;
mod spell;
mod storage;
mod ui;
mod win;

use app::{App, APP};
use std::{
    ffi::{OsStr, OsString},
    io::ErrorKind,
    mem::zeroed,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null,
};
use storage::SessionStore;
use win::*;

// The earlier build stored sessions here. Retaining both lookup paths is
// intentional: changing either silently would make unsaved tabs disappear.
fn profile_override() -> Option<OsString> {
    std::env::var_os("FOLIO_PROFILE").or_else(|| std::env::var_os("RUST_NOTEPAD_PROFILE"))
}
fn root_dir() -> Option<PathBuf> {
    if let Some(v) = profile_override() {
        let dir = PathBuf::from(v);
        if dir.is_absolute() {
            return Some(dir);
        }
    }
    std::env::var_os("LOCALAPPDATA").map(|p| Path::new(&p).join("RustNotepad"))
}
// Only send command-line paths to a primary window owned by this executable.
unsafe fn same_executable(h: H) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> H;
        fn QueryFullProcessImageNameW(
            process: H,
            flags: u32,
            name: *mut u16,
            chars: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: H) -> i32;
    }
    let Ok(own) = std::env::current_exe() else {
        return false;
    };
    let mut pid = 0;
    if GetWindowThreadProcessId(h, &mut pid) == 0 || pid == 0 {
        return false;
    }
    let process = OpenProcess(0x1000, 0, pid);
    if process.is_null() {
        return false;
    }
    let mut path = vec![0u16; 32768];
    let mut length = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) != 0;
    CloseHandle(process);
    ok && path[..length as usize]
        .iter()
        .copied()
        .eq(own.as_os_str().encode_wide())
}
fn send_to_main(paths: &[PathBuf]) -> bool {
    unsafe {
        let h = FindWindowW(wide(MAIN).as_ptr(), null());
        if h.is_null() || !same_executable(h) {
            return false;
        }
        let mut file_list = Vec::<u16>::new();
        for f in paths {
            file_list.extend(f.as_os_str().encode_wide());
            file_list.push(0);
        }
        file_list.push(0);
        if file_list.len() > 524288 {
            return false;
        }
        let b = CopyData {
            id: 0x52544e50,
            bytes: (file_list.len() * 2) as _,
            data: file_list.as_ptr().cast(),
        };
        let mut ok = 0usize;
        let sent = SendMessageTimeoutW(h, WM_COPYDATA, 0, &b as *const _ as _, 2, 3500, &mut ok);
        if sent != 0 && ok == 1 {
            if IsIconic(h) != 0 {
                ShowWindow(h, 9);
            }
            SetForegroundWindow(h);
            true
        } else {
            false
        }
    }
}
fn instance(
    root: &Path,
    paths: &[PathBuf],
    new_window: bool,
) -> std::io::Result<Option<(PathBuf, SessionStore, bool)>> {
    let mut busy = false;
    if !new_window {
        match SessionStore::acquire(root) {
            Ok(s) => return Ok(Some((root.to_owned(), s, true))),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                busy = true;
                if profile_override().is_none() && send_to_main(paths) {
                    return Ok(None);
                }
            }
            Err(e) => return Err(e),
        }
    }
    for i in 1..=256 {
        let dir = root.join(format!("window-{i}"));
        if dir.join("pending").exists() {
            continue;
        }
        match SessionStore::acquire(&dir) {
            Ok(s) => {
                std::fs::write(dir.join("pending"), b"1\n")?;
                return Ok(Some((dir, s, false)));
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let (en, ru) = if busy {
        (
            "Another copy of folio is not responding.",
            "Другой экземпляр folio не отвечает.",
        )
    } else {
        ("Too many open windows.", "Открыто слишком много окон.")
    };
    Err(storage::problem(ErrorKind::Other, en, ru))
}
fn collect_closed_windows(
    root: &Path,
    session: &mut storage::Session,
    store: &SessionStore,
) -> std::io::Result<()> {
    // Separate processes never overwrite one another. Merge only after acquiring a
    // closed secondary session, and commit the combined snapshot before cleanup.
    for item in std::fs::read_dir(root)? {
        let item = item?;
        let path = item.path();
        let name = item.file_name();
        let name = name.to_string_lossy();
        if !name
            .strip_prefix("window-")
            .is_some_and(|n| n.parse::<u32>().is_ok_and(|x| (1..=256).contains(&x)))
            || !item.file_type()?.is_dir()
            || !path.join("pending").is_file()
        {
            continue;
        }
        if let Ok(extra) = SessionStore::acquire(&path) {
            let Ok(mut docs) = extra.load() else { continue };
            if !docs.tabs.is_empty() {
                if session.tabs.is_empty() {
                    session.active = docs.active
                }
                session.tabs.append(&mut docs.tabs);
                store.save(session)?;
            }
            extra.clear()?;
            std::fs::remove_file(path.join("pending"))?;
        }
    }
    Ok(())
}
fn argv() -> (bool, Vec<PathBuf>) {
    let mut paths = vec![];
    let mut new_window = false;
    let mut args = true;
    for a in std::env::args_os().skip(1) {
        if args && a == OsStr::new("--new-window") {
            new_window = true
        } else if args && a == OsStr::new("--") {
            args = false
        } else if a != OsString::new() {
            let p = PathBuf::from(a);
            paths.push(std::path::absolute(&p).unwrap_or(p));
        }
    }
    (new_window, paths)
}
fn init() -> std::io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(-4isize as H);
        let (new_window, paths) = argv();
        let root = root_dir().ok_or_else(|| {
            storage::problem(
                ErrorKind::NotFound,
                "Cannot locate LocalAppData for private drafts.",
                "Не удалось найти папку LocalAppData для черновиков.",
            )
        })?;
        let Some((dir, store, primary)) = instance(&root, &paths, new_window)? else {
            return Ok(());
        };
        let mut session = store.load()?;
        let prefs = settings::Prefs::load(&root);
        if primary {
            collect_closed_windows(&root, &mut session, &store)?;
        }
        let restored = session.tabs.len();
        let icon = app_icon();
        let class = if primary { MAIN } else { "folio.Secondary.v1" };
        if !init_class(class, frame::proc, icon, 8)
            || !init_class(PANEL, events::panel_proc, NIL, 0)
            || !init_class(POPUP, popup::proc, NIL, 0x20000)
            || !init_class(DIALOG, dialogs::prompt_proc, NIL, 0)
        {
            return Err(std::io::Error::last_os_error());
        }
        let mut state = App::new(dir, store, session, prefs, primary);
        let bounds = state.initial_bounds();
        let h = create(0x10, class, "folio", 0x02cf0000, bounds, NIL, 0);
        if h.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        state.h = h;
        state.dpi = GetDpiForWindow(h).max(96);
        let zoomed = state.prefs.maximized;
        APP.with(|p| *p.borrow_mut() = Some(state));
        SetWindowPos(h, NIL, 0, 0, 0, 0, 0x37);
        let mut started = false;
        APP.with(|p| {
            let mut b = p.borrow_mut();
            let a = b.as_mut().unwrap();
            started = a.start()
        });
        if !started {
            DestroyWindow(h);
            return Ok(());
        }
        ShowWindow(h, if zoomed { 3 } else { 5 });
        UpdateWindow(h);
        APP.with(|p| {
            if let Some(a) = p.borrow_mut().as_mut() {
                focus(a.edit());
                a.reconcile(restored);
                a.open_paths_from_ui(paths);
            }
        });
        let mut m: Msg = zeroed();
        loop {
            let r = GetMessageW(&mut m, NIL, 0, 0);
            if r < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if r == 0 {
                break;
            }
            if events::pretranslate(&m) {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
            events::after(&m);
        }
        APP.with(|p| p.borrow_mut().take());
        if !icon.is_null() {
            DestroyIcon(icon);
        }
        Ok(())
    }
}
fn main() {
    if let Err(e) = init() {
        let ru = locale::russian();
        let detail = locale::describe(&e, ru);
        let preserved = if ru {
            "Ваши файлы и черновики не были перезаписаны."
        } else {
            "Your existing files and drafts have not been overwritten."
        };
        error(NIL, format!("folio\n\n{detail}\n\n{preserved}"));
    }
}

#[cfg(test)]
#[path = "../tests/caption.rs"]
mod caption;
#[cfg(test)]
#[path = "../tests/compositor.rs"]
mod compositor;
