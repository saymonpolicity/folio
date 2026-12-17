//! Ordered explicit file opens. At most one file is read/converted in flight;
//! waiting requests own paths, not whole documents. Idle windows own no worker.
use super::{decode_checked, problem, read_handle_from, Tab, MAX_DOCUMENT};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, ErrorKind, Read},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{sync_channel, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_PENDING: usize = 128;

#[derive(Debug)]
pub struct Request {
    pub path: PathBuf,
    generation: u64,
}
pub struct Prepared {
    pub tab: Tab,
    pub native: Vec<u16>,
}
type OpenResult = io::Result<Prepared>;
struct Job {
    request: Request,
    receive: Receiver<OpenResult>,
    cancel: Arc<AtomicBool>,
    since: Instant,
}
pub enum Done {
    Open(Request, OpenResult),
    Cancelled,
}
#[derive(Default)]
pub struct OpenQueue {
    waiting: VecDeque<Request>,
    active: Option<Job>,
    generation: u64,
}
impl Drop for OpenQueue {
    fn drop(&mut self) {
        if let Some(job) = &self.active {
            job.cancel.store(true, Relaxed);
        }
    }
}
impl OpenQueue {
    /// All or none: a shell retry after a rejection must not duplicate part of the batch.
    pub fn enqueue(&mut self, paths: Vec<PathBuf>) -> bool {
        if self.waiting.len() + usize::from(self.active.is_some()) + paths.len() > MAX_PENDING {
            return false;
        }
        self.waiting.extend(paths.into_iter().map(|path| Request {
            path,
            generation: self.generation,
        }));
        true
    }
    pub fn next(&mut self) -> Option<Request> {
        self.active
            .is_none()
            .then(|| self.waiting.pop_front())
            .flatten()
    }
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }
    pub fn can_cancel(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|j| !j.cancel.load(Relaxed))
            || !self.waiting.is_empty()
    }
    pub fn hint_due(&self) -> bool {
        self.active.as_ref().is_some_and(|j| {
            !j.cancel.load(Relaxed) && j.since.elapsed() >= Duration::from_millis(160)
        })
    }
    pub fn cancel(&mut self) -> bool {
        if !self.can_cancel() {
            return false;
        }
        self.waiting.clear();
        if let Some(job) = &self.active {
            // Don't detach an arbitrary blocking ReadFile into a second worker.
            // Completion will be discarded even if the syscall can't stop yet.
            job.cancel.store(true, Relaxed);
        }
        self.preserve_active();
        true
    }
    pub fn preserve_active(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
    pub fn should_focus(&self, request: &Request) -> bool {
        request.generation == self.generation
    }
    pub fn start(
        &mut self,
        request: Request,
        notify: impl FnOnce() + Send + 'static,
    ) -> Result<(), (Request, io::Error)> {
        self.spawn(request, prepare, notify)
    }
    fn spawn(
        &mut self,
        request: Request,
        read: impl FnOnce(PathBuf, &AtomicBool) -> OpenResult + Send + 'static,
        notify: impl FnOnce() + Send + 'static,
    ) -> Result<(), (Request, io::Error)> {
        debug_assert!(!self.busy());
        let path = request.path.clone();
        let (send, receive) = sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let since = Instant::now();
        if let Err(e) = thread::Builder::new()
            .name("folio-open".into())
            .spawn(move || {
                if send.send(read(path, &worker_cancel)).is_ok() {
                    notify();
                }
            })
        {
            return Err((request, e));
        }
        self.active = Some(Job {
            request,
            receive,
            cancel,
            since,
        });
        Ok(())
    }
    pub fn poll(&mut self) -> Option<Done> {
        let job = self.active.as_ref()?;
        let result = match job.receive.try_recv() {
            Ok(it) => it,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(problem(
                ErrorKind::Other,
                "Could not finish loading the document.",
                "Не удалось закончить загрузку документа.",
            )),
        };
        let job = self.active.take().unwrap();
        Some(if job.cancel.load(Relaxed) {
            Done::Cancelled
        } else {
            Done::Open(job.request, result)
        })
    }
}

fn check_cancelled(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Relaxed) {
        // Read::read_to_end retries ErrorKind::Interrupted; cancellation must
        // leave that loop immediately instead of becoming an infinite retry.
        Err(problem(
            ErrorKind::Other,
            "File opening was cancelled.",
            "Открытие файла отменено.",
        ))
    } else {
        Ok(())
    }
}

struct Cancellable<'a> {
    file: &'a File,
    stop: &'a AtomicBool,
}
impl Read for Cancellable<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        check_cancelled(self.stop)?;
        // Bound the checks while a regular disk file is streaming. If the OS
        // itself blocks inside a read, the UI still discards the eventual result.
        let chunk = buf.len().min(1 << 20);
        self.file.read(&mut buf[..chunk])
    }
}

fn prepare(path: PathBuf, stop: &AtomicBool) -> OpenResult {
    check_cancelled(stop)?;
    let path = std::path::absolute(path)?;
    let file = File::open(&path)?;
    let raw = read_handle_from(&file, Cancellable { file: &file, stop }, MAX_DOCUMENT)?;
    let tab = decode_checked(path, raw, || check_cancelled(stop))?;
    let mut units = tab.text.encode_utf16();
    let mut native = Vec::new();
    let len = utf16_len(&tab.text);
    check_cancelled(stop)?;
    native.try_reserve_exact(len + 1).map_err(|_| {
        problem(
            ErrorKind::OutOfMemory,
            "Insufficient memory to display the file.",
            "Недостаточно памяти для отображения файла.",
        )
    })?;
    for _ in 0..len.div_ceil(65536) {
        check_cancelled(stop)?;
        native.extend((&mut units).take(65536));
    }
    native.push(0);
    Ok(Prepared { tab, native })
}

/// Count the exact native buffer size without decoding every scalar twice.
/// In UTF-8 each non-continuation starts one scalar; a four-byte lead adds one
/// extra UTF-16 unit. &str guarantees the sequence and leads are valid.
pub(crate) fn utf16_len(text: &str) -> usize {
    #[cfg(target_arch = "x86_64")]
    if text.len() >= 256 {
        use std::arch::x86_64::*;
        let (blocks, tail) = text.as_bytes().as_chunks::<16>();
        let (mut continued, mut supplementary) = (0usize, 0usize);
        let mask_cont = unsafe { _mm_set1_epi8(0xc0u8 as i8) };
        let prefix_cont = unsafe { _mm_set1_epi8(0x80u8 as i8) };
        let mask_high = unsafe { _mm_set1_epi8(0xf8u8 as i8) };
        let prefix_high = unsafe { _mm_set1_epi8(0xf0u8 as i8) };
        for block in blocks {
            // SAFETY: each block has 16 initialized bytes; SSE2 is mandatory
            // for x86_64. Neither the length nor the alignment is speculative.
            let (a, b) = unsafe {
                let v = _mm_loadu_si128(block.as_ptr().cast());
                let a = _mm_cmpeq_epi8(_mm_and_si128(v, mask_cont), prefix_cont);
                let b = _mm_cmpeq_epi8(_mm_and_si128(v, mask_high), prefix_high);
                (_mm_movemask_epi8(a) as u32, _mm_movemask_epi8(b) as u32)
            };
            continued += a.count_ones() as usize;
            supplementary += b.count_ones() as usize;
        }
        for &b in tail {
            continued += usize::from(b & 0xc0 == 0x80);
            supplementary += usize::from(b & 0xf8 == 0xf0);
        }
        return text.len() - continued + supplementary;
    }
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn utf16_capacity_counts_every_scalar_across_block_boundaries() {
        let every: String = (0..=0x10ffff).filter_map(char::from_u32).collect();
        assert_eq!(utf16_len(&every), every.encode_utf16().count());
        for shift in 0..=32 {
            let prefix = "a".repeat(shift);
            for repeat in 0..=60 {
                let t = prefix.clone() + &"aЖ末😀".repeat(repeat);
                assert_eq!(utf16_len(&t), t.encode_utf16().count());
            }
        }
    }

    #[test]
    fn oversized_sparse_file_is_rejected_before_allocating_its_text() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("folio-oversize-{}-{unique}", std::process::id()));
        let f = File::create(&path).unwrap();
        f.set_len(MAX_DOCUMENT as u64 + 1).unwrap();
        drop(f);
        let result = prepare(path.clone(), &AtomicBool::new(false));
        std::fs::remove_file(path).unwrap();
        assert_eq!(result.err().unwrap().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn slow_open_never_blocks_poll_or_queues_two_documents() {
        let mut q = OpenQueue::default();
        assert!(q.enqueue(vec!["a".into(), "b".into()]));
        let first = q.next().unwrap();
        assert_eq!(first.path, PathBuf::from("a"));
        let (release, wait) = sync_channel(0);
        let (done, signal) = channel();
        assert!(q
            .spawn(
                first,
                move |path, _| {
                    wait.recv_timeout(Duration::from_secs(2)).unwrap();
                    Ok(Prepared {
                        tab: Tab {
                            path: Some(path),
                            ..Tab::default()
                        },
                        native: vec![0],
                    })
                },
                move || {
                    done.send(()).unwrap();
                },
            )
            .is_ok());
        assert!(q.next().is_none());
        assert!(q.poll().is_none());
        q.preserve_active(); // A click or edit while I/O is pending wins.
        release.send(()).unwrap();
        signal.recv_timeout(Duration::from_secs(2)).unwrap();
        let Done::Open(req, result) = q.poll().unwrap() else {
            panic!("unexpected cancellation")
        };
        assert!(!q.should_focus(&req));
        assert_eq!(result.unwrap().tab.path, Some("a".into()));
        let next = q.next().unwrap();
        assert_eq!(next.path, PathBuf::from("b"));
        assert!(!q.should_focus(&next));
        assert!(q.enqueue(vec!["c".into()]));
        let fresh = q.next().unwrap();
        assert!(q.should_focus(&fresh)); // A later explicit open can take focus.
    }

    #[test]
    fn cancelling_discards_even_a_late_success_and_preserves_new_requests() {
        let mut q = OpenQueue::default();
        assert!(q.enqueue(vec!["active".into(), "also-cancelled".into()]));
        let first = q.next().unwrap();
        let (release, wait) = sync_channel(0);
        let (done, signal) = channel();
        assert!(q
            .spawn(
                first,
                move |path, stop| {
                    wait.recv_timeout(Duration::from_secs(2)).unwrap();
                    assert!(stop.load(Relaxed));
                    Ok(Prepared {
                        tab: Tab {
                            path: Some(path),
                            ..Tab::default()
                        },
                        native: vec![0],
                    })
                },
                move || {
                    done.send(()).unwrap();
                }
            )
            .is_ok());
        assert!(q.cancel());
        assert!(!q.can_cancel());
        assert!(q.enqueue(vec!["new".into()]));
        assert!(q.next().is_none());
        release.send(()).unwrap();
        signal.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(q.poll(), Some(Done::Cancelled)));
        assert_eq!(q.next().unwrap().path, PathBuf::from("new"));
        assert!(q.next().is_none());
    }
    #[test]
    fn pre_cancelled_open_does_not_try_the_path() {
        let err = prepare("no-disk-access-needed.txt".into(), &AtomicBool::new(true))
            .err()
            .unwrap();
        assert_eq!(err.kind(), ErrorKind::Other);
        assert!(err.to_string().contains("cancelled"));
    }

    #[test]
    fn rejects_over_capacity_without_accepting_part_of_batch() {
        let mut q = OpenQueue::default();
        let all = (0..MAX_PENDING).map(|i| i.to_string().into()).collect();
        assert!(q.enqueue(all));
        assert!(!q.enqueue(vec!["overflow".into()]));
        for i in 0..MAX_PENDING {
            assert_eq!(q.next().unwrap().path, PathBuf::from(i.to_string()));
        }
        assert!(q.next().is_none());
    }

    #[test]
    fn prepare_preserves_encoding_crlf_and_supplementary_unicode() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("folio-open-{}-{unique}", std::process::id()));
        let raw: Vec<_> = std::iter::once(0xfeff)
            .chain("Ёж 😀\nЛиния\rFoo\r\nBar".encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        std::fs::write(&path, &raw).unwrap();
        let loaded = prepare(path.clone(), &AtomicBool::new(false));
        let unchanged = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let loaded = loaded.unwrap();
        assert_eq!(loaded.tab.encoding, super::super::Encoding::Utf16Le);
        assert_eq!(loaded.tab.text, "Ёж 😀\r\nЛиния\r\nFoo\r\nBar");
        assert_eq!(
            loaded.native,
            loaded
                .tab
                .text
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>()
        );
        assert_eq!(raw, unchanged);
    }
}
