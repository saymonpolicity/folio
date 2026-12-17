//! One durable snapshot at a time. A final save or clear always joins the
//! previous worker first so an old generation cannot overwrite newer state.
use super::{problem, Session, SessionStore};
use std::{
    io::{self, ErrorKind},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

pub struct SessionWriter {
    store: Arc<Mutex<SessionStore>>,
    running: Option<JoinHandle<io::Result<()>>>,
}
fn unavailable() -> io::Error {
    problem(
        ErrorKind::Other,
        "The draft writer is unavailable.",
        "Фоновая запись черновиков недоступна.",
    )
}
impl SessionWriter {
    pub fn new(store: SessionStore) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            running: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }
    pub fn start(&mut self, snapshot: Session) -> io::Result<()> {
        self.start_with(snapshot, || {})
    }
    fn start_with(
        &mut self,
        snapshot: Session,
        before: impl FnOnce() + Send + 'static,
    ) -> io::Result<()> {
        if self.busy() {
            return Err(problem(
                ErrorKind::WouldBlock,
                "Another draft save is in progress.",
                "Другая запись черновиков ещё не завершена.",
            ));
        }
        let store = Arc::clone(&self.store);
        self.running = Some(thread::Builder::new().name("folio-drafts".into()).spawn(
            move || {
                before();
                store.lock().map_err(|_| unavailable())?.save(&snapshot)
            },
        )?);
        Ok(())
    }
    pub fn poll(&mut self) -> Option<io::Result<()>> {
        if self.running.as_ref()?.is_finished() {
            self.wait()
        } else {
            None
        }
    }
    pub fn wait(&mut self) -> Option<io::Result<()>> {
        self.running
            .take()
            .map(|t| t.join().unwrap_or_else(|_| Err(unavailable())))
    }
    pub fn save_now(&mut self, latest: &Session) -> io::Result<()> {
        // A newer full snapshot retries the same target, even if the older
        // asynchronous write failed. Do not let that error suppress the retry.
        let _ = self.wait();
        self.store.lock().map_err(|_| unavailable())?.save(latest)
    }
    pub fn clear(&mut self) -> io::Result<()> {
        let _ = self.wait();
        self.store.lock().map_err(|_| unavailable())?.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DocumentText, Tab};
    use super::*;
    use std::sync::mpsc::{channel, sync_channel};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    fn directory() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("folio-writer-{}-{n}", std::process::id()))
    }
    fn revision(text: &str) -> Session {
        Session {
            tabs: vec![Tab {
                text: text.into(),
                dirty: true,
                ..Tab::default()
            }],
            active: 0,
        }
    }
    #[test]
    fn snapshot_clone_shares_text_but_replacing_one_version_keeps_the_other() {
        let mut live = revision("Длинный текст 😀");
        let snap = live.clone();
        let (DocumentText(a), DocumentText(b)) = (&live.tabs[0].text, &snap.tabs[0].text);
        assert!(Arc::ptr_eq(a, b));
        live.tabs[0].text = "new input".into();
        assert_eq!(snap.tabs[0].text, "Длинный текст 😀");
        assert_eq!(live.tabs[0].text, "new input");
    }
    #[test]
    fn final_save_cannot_be_overwritten_by_a_delayed_old_snapshot() {
        let path = directory();
        let mut writer = SessionWriter::new(SessionStore::acquire(&path).unwrap());
        let (allow, gate) = sync_channel(0);
        let (begun, busy) = channel();
        writer
            .start_with(revision("older draft"), move || {
                begun.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(3)).unwrap();
            })
            .unwrap();
        busy.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(writer.poll().is_none());
        assert_eq!(
            writer
                .start(revision("queued too early"))
                .unwrap_err()
                .kind(),
            ErrorKind::WouldBlock
        );
        let (ready, when) = channel();
        let final_save = thread::spawn(move || {
            ready.send(()).unwrap();
            writer.save_now(&revision("newer unsaved text")).unwrap();
            drop(writer);
        });
        when.recv_timeout(Duration::from_secs(3)).unwrap();
        allow.send(()).unwrap();
        final_save.join().unwrap();
        let restored = SessionStore::acquire(&path).unwrap().load().unwrap();
        assert!(restored == revision("newer unsaved text"));
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn final_valid_snapshot_retries_after_an_invalid_old_write() {
        let path = directory();
        let mut writer = SessionWriter::new(SessionStore::acquire(&path).unwrap());
        writer.start(revision("bad\0text")).unwrap();
        writer.save_now(&revision("valid latest")).unwrap();
        drop(writer);
        let restored = SessionStore::acquire(&path).unwrap().load().unwrap();
        assert!(restored == revision("valid latest"));
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn clear_cannot_revive_a_pending_snapshot() {
        let path = directory();
        let mut writer = SessionWriter::new(SessionStore::acquire(&path).unwrap());
        writer.start(revision("discarded draft")).unwrap();
        writer.clear().unwrap();
        drop(writer);
        assert!(SessionStore::acquire(&path)
            .unwrap()
            .load()
            .unwrap()
            .tabs
            .is_empty());
        std::fs::remove_dir_all(path).unwrap();
    }
}
