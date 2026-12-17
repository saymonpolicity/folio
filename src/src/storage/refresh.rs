//! One-shot, asynchronous reconciliation of local files after restoring a snapshot.
//! No document text is cloned when scheduling the work. An edited buffer is
//! never returned for replacement; only the UI thread can decide to apply updates.
use super::{checksum, decode_document, invalid, read_handle, Tab, MAX_DOCUMENT};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    sync::mpsc::{sync_channel, Receiver},
    thread,
};

#[derive(Debug)]
pub enum DiskState {
    Changed(Tab),
    Conflict,
    Missing,
    Unavailable,
}

#[derive(Debug)]
struct Request {
    path: PathBuf,
    bytes: u64,
    crc: u64,
    draft: bool,
}

#[derive(Debug)]
pub struct DiskUpdate {
    before: Request,
    pub state: DiskState,
}

impl DiskUpdate {
    /// Does not imply permission to overwrite an edit made after this request.
    /// The UI must also check dirty, stale and the native EM_GETMODIFY flag.
    pub fn matches(&self, tab: &Tab) -> bool {
        tab.path.as_deref() == Some(self.before.path.as_path())
            && tab
                .stamp
                .as_ref()
                .is_some_and(|s| s.bytes == self.before.bytes && s.checksum == self.before.crc)
    }
}

/// Call after first paint. Drain with try_recv; stop polling when disconnected.
/// No worker, queue or I/O at all for an empty or untitled-only session.
pub fn refresh_async(tabs: &[Tab]) -> Option<Receiver<DiskUpdate>> {
    let requests: Vec<_> = tabs
        .iter()
        .filter_map(|t| {
            let path = t.path.as_ref()?;
            let stamp = t.stamp.as_ref()?;
            if !eligible_path(path) {
                return None;
            }
            Some(Request {
                path: path.clone(),
                bytes: stamp.bytes,
                crc: stamp.checksum,
                draft: t.dirty,
            })
        })
        .collect();
    spawn(requests, check)
}

fn spawn(
    requests: Vec<Request>,
    check: impl Fn(&Request) -> io::Result<Option<DiskState>> + Send + 'static,
) -> Option<Receiver<DiskUpdate>> {
    if requests.is_empty() {
        return None;
    }
    // Rendezvous: a queue of changed, large documents cannot build up behind the UI.
    let (sender, receiver) = sync_channel(0);
    thread::Builder::new()
        .name("notepad-files".into())
        .spawn(move || {
            for before in requests {
                let state = match check(&before) {
                    Ok(None) => continue,
                    Ok(Some(state)) => state,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => DiskState::Missing,
                    Err(_) => DiskState::Unavailable,
                };
                if sender.send(DiskUpdate { before, state }).is_err() {
                    break;
                }
            }
        })
        .ok()?;
    Some(receiver)
}

#[cfg(windows)]
fn drive(path: &Path) -> Option<u8> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return None;
    };
    if !drive.is_ascii_alphabetic() || parts.next() != Some(Component::RootDir) {
        return None;
    }
    let mut has_name = false;
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        if name.as_encoded_bytes().contains(&b':') {
            return None;
        }
        has_name = true;
    }
    has_name.then_some(drive)
}

#[cfg(windows)]
fn eligible_path(path: &Path) -> bool {
    drive(path).is_some()
}
#[cfg(not(windows))]
fn eligible_path(path: &Path) -> bool {
    path.is_absolute()
}

#[cfg(windows)]
fn fixed(path: &Path) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let Some(letter) = drive(path) else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // DRIVE_FIXED, never a mapped remote drive
}

#[cfg(windows)]
fn skip_attributes(attributes: u32) -> bool {
    // Reparse point, offline, recall-on-open, recall-on-data-access, unpinned.
    attributes & (0x400 | 0x1000 | 0x40000 | 0x400000 | 0x100000) != 0
}

fn skip(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if skip_attributes(meta.file_attributes()) {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn check(r: &Request) -> io::Result<Option<DiskState>> {
    #[cfg(windows)]
    if !fixed(&r.path) {
        return Ok(None);
    }
    // Check each parent before touching its child; don't traverse a junction to
    // a share or hydrate a virtual folder as a side effect of opening the app.
    let ancestors: Vec<_> = r.path.ancestors().collect();
    for path in ancestors.into_iter().rev().skip(1) {
        if skip(&fs::symlink_metadata(path)?) {
            return Ok(None);
        }
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .share_mode(1 | 4)
            .custom_flags(0x00200000 | 0x08000000); // OPEN_REPARSE_POINT | SEQUENTIAL_SCAN
    }
    let mut file = options.open(&r.path)?;
    let meta = file.metadata()?;
    if skip(&meta) {
        return Ok(None);
    }
    if !meta.is_file() {
        return Err(invalid("Not a regular file", "Это не обычный файл"));
    }
    if meta.len() == r.bytes {
        if meta.len() > MAX_DOCUMENT as u64 {
            return Err(invalid("File is too large", "Файл слишком большой"));
        }
        let mut hash = 0;
        let mut buffer = [0u8; 32 * 1024];
        let mut remaining = meta.len();
        while remaining != 0 {
            let take = buffer.len().min(remaining as usize);
            file.read_exact(&mut buffer[..take])?;
            hash = checksum(hash, &buffer[..take]);
            remaining -= take as u64;
        }
        if hash == r.crc {
            return Ok(None);
        }
        if !r.draft {
            file.rewind()?;
        }
    }
    if r.draft {
        return Ok(Some(DiskState::Conflict));
    }
    let bytes = read_handle(file, MAX_DOCUMENT)?;
    Ok(Some(DiskState::Changed(decode_document(
        r.path.clone(),
        bytes,
    )?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc::{channel, TryRecvError},
        time::Duration,
    };

    #[test]
    fn delayed_disk_does_not_block_the_caller_or_need_a_busy_loop() {
        let (gate, wait) = channel();
        let (started, ready) = channel();
        let req = Request {
            path: PathBuf::from("fake"),
            bytes: 0,
            crc: 0,
            draft: false,
        };
        let rx = spawn(vec![req], move |_| {
            started.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(Some(DiskState::Missing))
        })
        .unwrap();
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        gate.send(()).unwrap();
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap().state,
            DiskState::Missing
        ));
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn skip_unc_devices_ads_and_reparse_or_remote_attributes() {
        // All decisions below are pure. No filesystem or network access.
        for unsafe_name in [
            r"\\server\share\a.txt",
            r"\\?\UNC\server\share\a.txt",
            r"\\.\pipe\demo",
            r"\\?\GLOBALROOT\Device\Foo",
            r"Z:relative.txt",
            r"C:\temp\..\sample",
            r"D:\local\file.txt:stream",
            r"\relative\path",
            r"normal.txt",
        ] {
            assert!(!eligible_path(Path::new(unsafe_name)), "{unsafe_name}");
        }
        assert_eq!(drive(Path::new(r"D:\folder\file.txt")), Some(b'D'));
        assert_eq!(drive(Path::new(r"\\?\D:\folder\file.txt")), Some(b'D'));
        assert!(!skip_attributes(0x20 | 0x2000));
        for flag in [0x400, 0x1000, 0x40000, 0x400000, 0x100000] {
            assert!(skip_attributes(0x20 | flag));
        }
    }
}
