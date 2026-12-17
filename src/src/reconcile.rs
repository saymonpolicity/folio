//! Startup disk reconciliation runs only after the first visible frame.
//! Never let a late disk result overwrite a newly edited or already dirty tab.
use crate::{
    app::App,
    storage::{self, DiskState, DiskUpdate},
    win::*,
};
use std::{
    cell::RefCell,
    sync::mpsc::{Receiver, TryRecvError},
};
thread_local! {static UPDATES:RefCell<Option<Receiver<DiskUpdate>>> = const{RefCell::new(None)};}
fn boundary(s: &str, offset: u32) -> u32 {
    let mut n = 0;
    for ch in s.chars() {
        let width = ch.len_utf16() as u32;
        if n + width > offset {
            break;
        }
        n += width;
        if n == offset {
            break;
        }
    }
    n
}
impl App {
    pub fn reconcile(&self, restored: usize) {
        if restored == 0 {
            return;
        }
        if let Some(rx) =
            storage::refresh_async(&self.docs.tabs[..restored.min(self.docs.tabs.len())])
        {
            let id = unsafe { SetTimer(self.h, 4, 60, NIL) };
            if id != 0 {
                UPDATES.with(|queue| *queue.borrow_mut() = Some(rx));
            }
        }
    }
    pub fn poll_updates(&mut self) {
        for _ in 0..2 {
            let next = UPDATES.with(|queue| queue.borrow().as_ref().map(Receiver::try_recv));
            match next {
                Some(Ok(update)) => self.apply_update(update),
                Some(Err(TryRecvError::Empty)) => break,
                _ => {
                    unsafe {
                        KillTimer(self.h, 4);
                    }
                    UPDATES.with(|queue| *queue.borrow_mut() = None);
                    break;
                }
            }
        }
    }
    fn apply_update(&mut self, update: DiskUpdate) {
        let Some(i) = self
            .docs
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| update.matches(t))
            .min_by_key(|(_, t)| t.dirty != matches!(&update.state, DiskState::Conflict))
            .map(|(i, _)| i)
        else {
            return;
        };
        let old = self.pages[i].h;
        self.capture(i, false);
        let t = &self.docs.tabs[i];
        let isolated = !t.dirty
            && !self.pages[i].stale
            && (old.is_null() || send(old, EM_GETMODIFY, 0, 0) == 0);
        let msg = match update.state {
            DiskState::Changed(mut fresh) if isolated => {
                fresh.selection = (
                    boundary(&fresh.text, t.selection.0),
                    boundary(&fresh.text, t.selection.1),
                );
                fresh.first_line = t.first_line;
                fresh.markdown = t.markdown;
                let prior = std::mem::replace(&mut self.docs.tabs[i], fresh);
                if !old.is_null() {
                    // Construct offscreen and keep the previous edit intact until all
                    // text was accepted; never destroy an edit on allocation failure.
                    let had_focus = unsafe { GetFocus() } == old;
                    self.pages[i].h = NIL;
                    if !self.load_editor(i) {
                        self.pages[i].h = old;
                        self.docs.tabs[i] = prior;
                        return;
                    }
                    unsafe {
                        DestroyWindow(old);
                    }
                    self.expire_status();
                    self.reflow();
                    if had_focus {
                        focus(self.pages[i].h);
                    }
                    self.status();
                }
                self.tr("Обновлено с диска", "Reloaded from disk")
            }
            DiskState::Conflict | DiskState::Changed(_) => self.tr(
                "Файл изменён вне приложения. Черновик сохранён.",
                "File changed on disk; kept your draft.",
            ),
            DiskState::Missing => {
                self.docs.tabs[i].dirty = true;
                self.tr(
                    "Файл не найден. Копия в черновиках.",
                    "File missing; kept as a draft.",
                )
            }
            DiskState::Unavailable => self.tr(
                "Не удалось сверить файл. Открыта копия.",
                "Couldn't read file; showing saved snapshot.",
            ),
        };
        self.caption();
        dirty(self.h, self.layout.title);
        self.notice(format!("{}: {msg}", self.pages[i].title));
        self.schedule()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn restored_selection_on_boundary() {
        let s = "X🐕";
        assert_eq!(super::boundary(s, 2), 1);
        assert_eq!(super::boundary(s, 99), 3);
        assert_eq!(super::boundary("", 1), 0);
    }
}
