//! Explicit opens: disk/decoding on one short-lived worker, Win32 HWNDs kept on
//! the UI thread. The current document stays usable until the new one is ready.
use crate::{
    app::{is_md, App},
    storage::opening::{Done, Prepared, Request},
    win::*,
};
use std::{io, path::PathBuf};

const WATCH: usize = 8;

impl App {
    pub fn open_queue_full(&self) {
        error(
            self.h,
            self.tr(
                "Слишком много файлов на открытие.",
                "Too many files waiting to open.",
            ),
        );
    }

    pub fn open_paths_from_ui(&mut self, paths: Vec<PathBuf>) {
        if !self.enqueue_open(paths) {
            self.open_queue_full();
        }
    }

    pub fn enqueue_open(&mut self, paths: Vec<PathBuf>) -> bool {
        if self.closing {
            return false;
        }
        let paths = paths
            .into_iter()
            .map(|p| std::path::absolute(&p).unwrap_or(p))
            .collect();
        if !self.opening.enqueue(paths) {
            return false;
        }
        self.advance_open();
        self.update_open_hint();
        true
    }

    fn existing_open(&mut self, req: &Request) -> bool {
        let Some(i) = self
            .docs
            .tabs
            .iter()
            .position(|t| t.path.as_ref() == Some(&req.path))
        else {
            return false;
        };
        if self.opening.should_focus(req) && !crate::events::composing(self.edit()) {
            self.switch_prepared(i, None);
        }
        true
    }

    fn open_error(&mut self, req: &Request, e: &io::Error) {
        let msg = format!(
            "{}\n\n{}",
            req.path.display(),
            crate::locale::describe(e, self.ru)
        );
        if self.opening.should_focus(req) {
            error(self.h, msg);
        } else {
            self.notice(msg);
        }
    }

    fn advance_open(&mut self) {
        while let Some(req) = self.opening.next() {
            if self.existing_open(&req) {
                continue;
            }
            let owner = self.h as usize;
            let own_pid = std::process::id();
            match self.opening.start(req, move || {
                let h = owner as H;
                let mut pid = 0;
                if unsafe { GetWindowThreadProcessId(h, &mut pid) } != 0 && pid == own_pid {
                    // No pointers or file contents are carried by this wake-up.
                    post(h, WM_OPEN_READY, 0, 0);
                }
            }) {
                Ok(()) => {
                    // A notification received during a nested modal loop can be
                    // ignored by the dispatcher; check again only while active.
                    unsafe {
                        SetTimer(self.h, WATCH, 180, NIL);
                    }
                    return;
                }
                Err((req, e)) => self.open_error(&req, &e),
            }
        }
        if !self.opening.busy() {
            unsafe {
                KillTimer(self.h, WATCH);
            }
        }
    }

    pub fn poll_open(&mut self) {
        if !self.closing {
            if let Some(result) = self.opening.poll() {
                match result {
                    Done::Open(req, Ok(prepared)) => self.install_open(req, prepared),
                    Done::Open(req, Err(e)) => self.open_error(&req, &e),
                    Done::Cancelled => {}
                }
                self.advance_open();
            }
            self.update_open_hint();
        }
    }

    fn update_open_hint(&mut self) {
        let show = self.opening.hint_due();
        if self.open_hint != show {
            self.open_hint = show;
            dirty(self.h, self.layout.status);
        }
    }

    pub fn cancel_open(&mut self) -> bool {
        if !self.opening.cancel() {
            return false;
        }
        self.update_open_hint();
        self.notice(
            self.tr("Открытие отменено", "Opening cancelled")
                .to_string(),
        );
        true
    }

    fn install_open(&mut self, req: Request, prepared: Prepared) {
        // The same path may have been saved into a tab during the read.
        if self.existing_open(&req) {
            return;
        }
        let activate = self.opening.should_focus(&req) && !crate::events::composing(self.edit());
        let blank = activate
            && self.docs.tabs.len() == 1
            && self.docs.tabs[0].path.is_none()
            && !self.docs.tabs[0].dirty
            && self.docs.tabs[0].text.is_empty()
            && (self.edit().is_null() || unsafe { GetWindowTextLengthW(self.edit()) } == 0);
        self.push(prepared.tab, is_md(&req.path));
        let i = self.pages.len() - 1;
        if activate {
            if !self.switch_prepared(i, Some(&prepared.native)) {
                self.pages.pop();
                self.docs.tabs.pop();
                return;
            }
            if blank {
                let prev = self.pages.remove(0);
                if !prev.h.is_null() {
                    unsafe {
                        DestroyWindow(prev.h);
                    }
                }
                self.docs.tabs.remove(0);
                self.docs.active = 0;
                self.reflow();
            }
        } else {
            // A late result must not pull the caret from a tab the user is editing.
            // Native view creation is lazy until this tab is actually selected.
            self.reflow();
        }
        self.prefs.add_recent(&req.path);
        self.schedule();
    }
}
