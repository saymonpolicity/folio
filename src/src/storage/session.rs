//! Session format v1. Every tab is a snapshot. Loading NEVER opens the paths
//! embedded in the snapshot, and saving a session NEVER writes to those paths.
use super::{
    atomic, checksum, invalid, opening::utf16_len, Encoding, Eol, Session, Stamp, Tab, MAX_SESSION,
};
use std::{
    cell::Cell,
    ffi::OsString,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufReader, BufWriter, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

// Keep the v1 file signature: drafts from earlier builds must stay readable.
const MAGIC: &[u8; 8] = b"RNPAD\x01\r\n";
const MAX_TABS: usize = 16_384;
const MAX_PATH_UNITS: usize = 32_767;
const STATE: &str = "session-v1.bin";

#[derive(Debug)]
pub struct SessionStore {
    path: PathBuf,
    _lock: File,
    writable: Cell<bool>,
}

impl SessionStore {
    /// Keep this object alive for the whole window lifetime. OS lock release also
    /// handles abnormal process termination. An old, empty lock file is harmless.
    pub fn acquire(dir: &Path) -> io::Result<Self> {
        let dir = std::path::absolute(dir)?;
        fs::create_dir_all(&dir)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let busy = || {
            super::problem(
                ErrorKind::AlreadyExists,
                "Another instance owns this session",
                "Этот сеанс открыт в другом экземпляре folio",
            )
        };
        let lock = match options.open(dir.join("session.lock")) {
            #[cfg(windows)]
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => return Err(busy()),
            other => other?,
        };
        match lock.try_lock() {
            Ok(()) => (),
            Err(TryLockError::WouldBlock) => return Err(busy()),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        let path = dir.join(STATE);
        let writable = Cell::new(!path.try_exists()?);
        Ok(Self {
            path,
            _lock: lock,
            writable,
        })
    }

    pub fn load(&self) -> io::Result<Session> {
        self.writable.set(false);
        let result = match File::open(&self.path) {
            Ok(file) => load_file(file),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Session::default()),
            Err(e) => Err(e),
        };
        self.writable.set(result.is_ok());
        result
    }

    pub fn save(&self, session: &Session) -> io::Result<()> {
        if !self.writable.get() {
            return Err(invalid(
                "Unread or damaged session: refusing to overwrite it.",
                "Сеанс не прочитан или повреждён. Исходный файл сеанса не перезаписан.",
            ));
        }
        atomic::write_with(&self.path, atomic::Target::Session, |file| {
            let mut output = BufWriter::new(file);
            encode(session, &mut output)?;
            output.flush()
        })
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => self.writable.set(true),
        }
        Ok(())
    }
}

#[cfg(windows)]
fn units(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().collect()
}
#[cfg(not(windows))]
fn units(path: &Path) -> Vec<u16> {
    path.to_string_lossy().encode_utf16().collect()
}
#[cfg(windows)]
fn os_string(path: &[u16]) -> io::Result<OsString> {
    use std::os::windows::ffi::OsStringExt;
    Ok(OsString::from_wide(path))
}
#[cfg(not(windows))]
fn os_string(path: &[u16]) -> io::Result<OsString> {
    Ok(String::from_utf16(path)
        .map_err(|_| invalid("Invalid UTF-16 path", "Некорректный путь в UTF-16"))?
        .into())
}

fn validate_header(count: usize, active: usize) -> io::Result<()> {
    if count > MAX_TABS || active >= count.max(1) {
        return Err(invalid(
            "Invalid tab count or active index",
            "Некорректное число вкладок или номер активной вкладки",
        ));
    }
    Ok(())
}

struct Encoder<W> {
    sink: W,
    len: usize,
    hash: u64,
}
impl<W: Write> Encoder<W> {
    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.sink.write_all(bytes)?;
        self.hash = checksum(self.hash, bytes);
        self.len += bytes.len();
        Ok(())
    }
}

fn encode(session: &Session, output: impl Write) -> io::Result<()> {
    validate_header(session.tabs.len(), session.active)?;
    let mut data = Encoder {
        sink: output,
        len: 0,
        hash: 0,
    };
    data.push(MAGIC)?;
    data.push(&(session.tabs.len() as u32).to_le_bytes())?;
    data.push(&(session.active as u32).to_le_bytes())?;
    let mut chunk = [0u8; 4096];
    for tab in &session.tabs {
        let path = tab.path.as_deref().map(units).unwrap_or_default();
        if path.len() > MAX_PATH_UNITS
            || path.contains(&0)
            || (tab.path.is_some() && path.is_empty())
        {
            return Err(invalid(
                "Invalid session path",
                "Некорректный путь в файле сеанса",
            ));
        }
        if tab.text.contains('\0') {
            return Err(invalid(
                "NUL in session text",
                "В тексте сеанса есть нулевой символ",
            ));
        }
        let extra = 64usize
            .saturating_add(2 * path.len())
            .saturating_add(tab.text.len())
            .saturating_add(tab.stamp.as_ref().map_or(0, |s| s.mixed.len()));
        if data.len.saturating_add(extra) > MAX_SESSION {
            return Err(invalid(
                "Session exceeds 512 MiB; save documents individually first.",
                "Сеанс больше 512 МиБ. Сначала сохраните документы по отдельности.",
            ));
        }
        if tab.markdown > 2 {
            return Err(invalid(
                "Unknown Markdown mode",
                "Неизвестный режим Markdown",
            ));
        }
        data.push(&[
            tab.encoding as u8,
            tab.eol as u8,
            tab.dirty as u8 | (tab.markdown << 1),
            tab.stamp.is_some() as u8,
        ])?;
        data.push(&tab.selection.0.to_le_bytes())?;
        data.push(&tab.selection.1.to_le_bytes())?;
        data.push(&tab.first_line.max(0).to_le_bytes())?;
        data.push(&(path.len() as u32).to_le_bytes())?;
        for words in path.chunks(chunk.len() / 2) {
            for (&word, slot) in words.iter().zip(chunk.chunks_exact_mut(2)) {
                slot.copy_from_slice(&word.to_le_bytes());
            }
            data.push(&chunk[..words.len() * 2])?;
        }
        data.push(&(tab.text.len() as u32).to_le_bytes())?;
        data.push(tab.text.as_bytes())?;
        if let Some(stamp) = &tab.stamp {
            data.push(&stamp.bytes.to_le_bytes())?;
            data.push(&stamp.checksum.to_le_bytes())?;
            data.push(&[stamp.eol as u8])?;
            data.push(&(stamp.mixed.len() as u32).to_le_bytes())?;
            for endings in stamp.mixed.chunks(chunk.len()) {
                for (&ending, slot) in endings.iter().zip(chunk.iter_mut()) {
                    *slot = ending as u8;
                }
                data.push(&chunk[..endings.len()])?;
            }
        }
    }
    data.sink.write_all(&data.hash.to_le_bytes())
}

struct Reader<R> {
    inner: R,
    remaining: usize,
    hash: u64,
}
fn truncated() -> io::Error {
    invalid("Truncated session", "Файл сеанса неполный")
}
fn checkpoint_memory() -> io::Error {
    super::problem(
        ErrorKind::OutOfMemory,
        "Insufficient memory to restore the session.",
        "Недостаточно памяти для восстановления сеанса.",
    )
}
impl<R: Read> Reader<R> {
    fn check(&self, n: usize) -> io::Result<()> {
        if n > self.remaining {
            Err(truncated())
        } else {
            Ok(())
        }
    }
    fn accept(&mut self, bytes: &[u8]) {
        self.hash = checksum(self.hash, bytes);
        self.remaining -= bytes.len();
    }
    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.check(N)?;
        let mut out = [0u8; N];
        self.inner.read_exact(&mut out).map_err(|e| {
            if e.kind() == ErrorKind::UnexpectedEof {
                truncated()
            } else {
                e
            }
        })?;
        self.accept(&out);
        Ok(out)
    }
    fn take(&mut self, n: usize) -> io::Result<Vec<u8>> {
        self.check(n)?;
        let mut out = Vec::new();
        out.try_reserve_exact(n).map_err(|_| checkpoint_memory())?;
        (&mut self.inner).take(n as u64).read_to_end(&mut out)?;
        if out.len() != n {
            return Err(truncated());
        }
        self.accept(&out);
        Ok(out)
    }
    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn flag(&mut self) -> io::Result<bool> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid(
                "Invalid session flag",
                "Некорректный параметр сеанса",
            )),
        }
    }
    fn encoding(&mut self) -> io::Result<Encoding> {
        [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
            Encoding::Ansi,
        ]
        .get(self.byte()? as usize)
        .copied()
        .ok_or_else(|| {
            invalid(
                "Invalid session encoding",
                "Некорректная кодировка в файле сеанса",
            )
        })
    }
    fn path(&mut self) -> io::Result<Option<PathBuf>> {
        let len = self.u32()? as usize;
        if len == 0 {
            return Ok(None);
        }
        if len > MAX_PATH_UNITS {
            return Err(invalid(
                "Session path is too long",
                "Путь в файле сеанса слишком длинный",
            ));
        }
        let wide: Vec<u16> = self
            .take(len * 2)?
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        if wide.contains(&0) {
            return Err(invalid(
                "NUL in session path",
                "В пути из файла сеанса есть нулевой символ",
            ));
        }
        Ok(Some(os_string(&wide)?.into()))
    }
}
fn eol(tag: u8) -> io::Result<Eol> {
    [Eol::CrLf, Eol::Lf, Eol::Cr]
        .get(tag as usize)
        .copied()
        .ok_or_else(|| invalid("Invalid EOL", "Некорректный формат переноса строк"))
}

fn load_file(file: File) -> io::Result<Session> {
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(invalid(
            "Not a regular session file",
            "Файл сеанса не обычный файл",
        ));
    }
    if meta.len() > MAX_SESSION as u64 {
        return Err(invalid(
            "Session exceeds 512 MiB.",
            "Сеанс превышает допустимые 512 МиБ.",
        ));
    }
    decode(BufReader::new(file), meta.len() as usize)
}

fn decode(input: impl Read, size: usize) -> io::Result<Session> {
    if size < 24 {
        return Err(invalid(
            "Unknown session format",
            "Неизвестный формат файла сеанса",
        ));
    }
    let mut read = Reader {
        inner: input,
        remaining: size - 8,
        hash: 0,
    };
    if &read.array::<8>()? != MAGIC {
        return Err(invalid(
            "Unknown session format",
            "Неизвестный формат файла сеанса",
        ));
    }
    let count = read.u32()? as usize;
    let active = read.u32()? as usize;
    validate_header(count, active)?;
    let mut tabs = Vec::new();
    tabs.try_reserve_exact(count)
        .map_err(|_| checkpoint_memory())?;
    for _ in 0..count {
        let encoding = read.encoding()?;
        let ending = eol(read.byte()?)?;
        // Original v1 files only used bit 0. Automatic mode retains their exact layout.
        let flags = read.byte()?;
        let dirty = flags & 1 != 0;
        let markdown = flags >> 1;
        if markdown > 2 {
            return Err(invalid(
                "Unknown Markdown mode",
                "Неизвестный режим Markdown",
            ));
        }
        let has_stamp = read.flag()?;
        let (start, end) = (read.u32()?, read.u32()?);
        let first_line = i32::try_from(read.u32()?)
            .map_err(|_| invalid("Bad scroll position", "Некорректная позиция прокрутки"))?;
        let path = read.path()?;
        let size = read.u32()? as usize;
        let text = String::from_utf8(read.take(size)?).map_err(|_| {
            invalid(
                "Bad UTF-8 in session",
                "Некорректный текст UTF-8 в файле сеанса",
            )
        })?;
        if text.contains('\0') {
            return Err(invalid(
                "NUL in session text",
                "В тексте сеанса есть нулевой символ",
            ));
        }
        let selection = if start == 0 && end == 0 {
            (0, 0)
        } else {
            let limit = utf16_len(&text) as u32;
            (start.min(limit), end.min(limit))
        };
        let stamp = if has_stamp {
            let bytes = read.u64()?;
            let checksum = read.u64()?;
            let original_eol = eol(read.byte()?)?;
            let n = read.u32()? as usize;
            read.check(n)?;
            let mut mixed = Vec::new();
            mixed
                .try_reserve_exact(n)
                .map_err(|_| checkpoint_memory())?;
            for i in 0..n.div_ceil(4096) {
                let bytes = read.take((n - i * 4096).min(4096))?;
                for byte in bytes {
                    mixed.push(eol(byte)?);
                }
            }
            Some(Stamp {
                bytes,
                checksum,
                eol: original_eol,
                mixed: std::sync::Arc::new(mixed),
            })
        } else {
            None
        };
        tabs.push(Tab {
            path,
            text: text.into(),
            dirty,
            markdown,
            encoding,
            eol: ending,
            selection,
            first_line,
            stamp,
        });
    }
    if read.remaining != 0 {
        return Err(invalid(
            "Unexpected bytes after last tab",
            "В файле сеанса есть лишние данные после последней вкладки",
        ));
    }
    let mut trailer = [0u8; 8];
    read.inner.read_exact(&mut trailer).map_err(|e| {
        if e.kind() == ErrorKind::UnexpectedEof {
            truncated()
        } else {
            e
        }
    })?;
    if read.hash != u64::from_le_bytes(trailer) {
        return Err(invalid(
            "Session checksum mismatch. The file was kept.",
            "Контрольная сумма сеанса не совпала. Файл сохранён без изменений.",
        ));
    }
    if read.inner.read(&mut [0u8; 1])? != 0 {
        return Err(invalid(
            "Session changed while loading.",
            "Файл сеанса изменился во время чтения.",
        ));
    }
    // A malformed payload can have allocated temporary tabs but none are
    // returned, displayed or writable until every byte and the CRC agree.
    Ok(Session { tabs, active })
}

#[cfg(test)]
mod streaming_tests {
    use super::*;

    #[test]
    fn streamed_restore_rejects_every_truncation_and_extra_outside_the_envelope() {
        let session = Session {
            tabs: vec![Tab {
                text: "проверяю 😀\r\nтекст".into(),
                dirty: true,
                ..Tab::default()
            }],
            active: 0,
        };
        let mut wire = Vec::new();
        encode(&session, &mut wire).unwrap();
        assert!(decode(&wire[..], wire.len()).unwrap() == session);
        for len in 0..wire.len() {
            assert!(decode(&wire[..len], wire.len()).is_err(), "{len}");
        }
        let mut extra = wire.clone();
        extra.push(0x42);
        assert!(decode(&extra[..], wire.len()).is_err());
        assert!(decode(&extra[..], extra.len()).is_err());
        let i = wire.len() - 1;
        wire[i] ^= 0x80;
        let error = decode(&wire[..], wire.len()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.to_string().contains("checksum mismatch"));
    }

    #[test]
    fn streamed_restore_roundtrips_a_large_mixed_line_map() {
        let path = PathBuf::from("synthetic-mixed.txt");
        let bytes = "text\n.\r\nend\r".repeat(5_000).into_bytes();
        let original = super::super::decode_document(path, bytes).unwrap();
        assert!(original.stamp.as_ref().unwrap().mixed.len() > 4096);
        let session = Session {
            tabs: vec![original],
            active: 0,
        };
        let mut wire = Vec::new();
        encode(&session, &mut wire).unwrap();
        assert!(decode(&wire[..], wire.len()).unwrap() == session);
    }
}
