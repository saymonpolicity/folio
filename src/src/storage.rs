//! Data layer for the native multiline EDIT. No GUI, framework, or external crates.
//! Paths are ordinary documents, not handles into the system Notepad package.
use std::{
    fmt,
    fs::File,
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

#[path = "storage/atomic.rs"]
mod atomic;
#[path = "storage/codec.rs"]
mod codec;
#[path = "storage/opening.rs"]
pub mod opening;
#[path = "storage/refresh.rs"]
mod refresh;
#[allow(unused_imports)]
pub use refresh::{refresh_async, DiskState, DiskUpdate};
#[path = "storage/session.rs"]
mod session;
pub use session::SessionStore;
#[path = "storage/writer.rs"]
mod writer;
#[allow(unused_imports)]
pub use writer::SessionWriter;

const MAX_DOCUMENT: usize = 128 * 1024 * 1024;
const MAX_SESSION: usize = 512 * 1024 * 1024;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Ansi,
}
impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Ansi => "ANSI",
        }
    }
}
impl Encoding {
    pub fn ui_label(self, ru: bool) -> &'static str {
        if ru && self == Self::Utf8Bom {
            "UTF-8 с BOM"
        } else {
            self.label()
        }
    }
}
impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Eol {
    #[default]
    CrLf,
    Lf,
    Cr,
}
impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Self::CrLf => "Windows (CRLF)",
            Self::Lf => "Unix (LF)",
            Self::Cr => "Macintosh (CR)",
        }
    }
}
impl fmt::Display for Eol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    bytes: u64,
    checksum: u64,
    eol: Eol,
    mixed: Arc<Vec<Eol>>,
}

/// The UI replaces edited text rather than mutating a shared allocation.
/// Snapshots can retain an immutable revision without copying its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentText(Arc<String>);
impl DocumentText {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}
impl std::ops::Deref for DocumentText {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl From<String> for DocumentText {
    fn from(text: String) -> Self {
        Self(Arc::new(text))
    }
}
impl From<&str> for DocumentText {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
impl PartialEq<&str> for DocumentText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl PartialEq<String> for DocumentText {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    pub path: Option<PathBuf>,
    pub text: DocumentText,
    pub dirty: bool,
    /// 0 = automatic by filename, 1 = Markdown source, 2 = formatted Markdown.
    pub markdown: u8,
    pub encoding: Encoding,
    pub eol: Eol,
    /// UTF-16 code-unit positions in the multiline control's CRLF text.
    pub selection: (u32, u32),
    pub first_line: i32,
    pub stamp: Option<Stamp>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

#[derive(Debug)]
struct Problem {
    en: std::borrow::Cow<'static, str>,
    ru: std::borrow::Cow<'static, str>,
}
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.en)
    }
}
impl std::error::Error for Problem {}

pub(crate) fn problem(
    kind: ErrorKind,
    en: impl Into<std::borrow::Cow<'static, str>>,
    ru: impl Into<std::borrow::Cow<'static, str>>,
) -> io::Error {
    io::Error::new(
        kind,
        Problem {
            en: en.into(),
            ru: ru.into(),
        },
    )
}

pub(crate) fn problem_text(err: &io::Error, ru: bool) -> Option<&str> {
    let p = err.get_ref()?.downcast_ref::<Problem>()?;
    Some(if ru { &p.ru } else { &p.en })
}

fn invalid(en: &'static str, ru: &'static str) -> io::Error {
    problem(ErrorKind::InvalidData, en, ru)
}

// CRC-64/XZ detects accidental corruption and ordinary external edits, not malicious tampering.
fn checksum(previous: u64, bytes: &[u8]) -> u64 {
    const TABLE: [[u64; 256]; 8] = {
        let mut tables = [[0; 256]; 8];
        let mut i = 0;
        while i < 256 {
            let mut v = i as u64;
            let mut bit = 0;
            while bit < 8 {
                v = (v >> 1) ^ if v & 1 != 0 { 0xc96c5795d7870f42 } else { 0 };
                bit += 1;
            }
            tables[0][i] = v;
            i += 1;
        }
        let mut n = 1;
        while n < 8 {
            let mut i = 0;
            while i < 256 {
                let v = tables[n - 1][i];
                tables[n][i] = tables[0][(v & 0xff) as usize] ^ (v >> 8);
                i += 1;
            }
            n += 1;
        }
        tables
    };
    let mut crc = !previous;
    let (blocks, tail) = bytes.as_chunks::<8>();
    for block in blocks {
        let c = (crc ^ u64::from_le_bytes(*block)).to_le_bytes();
        crc = TABLE[7][c[0] as usize]
            ^ TABLE[6][c[1] as usize]
            ^ TABLE[5][c[2] as usize]
            ^ TABLE[4][c[3] as usize]
            ^ TABLE[3][c[4] as usize]
            ^ TABLE[2][c[5] as usize]
            ^ TABLE[1][c[6] as usize]
            ^ TABLE[0][c[7] as usize];
    }
    for &b in tail {
        crc = TABLE[0][((crc as u8) ^ b) as usize] ^ (crc >> 8);
    }
    !crc
}

fn read_limited(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    read_handle(File::open(path)?, max)
}

fn read_handle(f: File, max: usize) -> io::Result<Vec<u8>> {
    read_handle_from(&f, &f, max)
}

fn read_handle_from(f: &File, reader: impl Read, max: usize) -> io::Result<Vec<u8>> {
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(invalid("Not a regular file", "Это не обычный файл"));
    }
    if meta.len() > max as u64 {
        return Err(invalid(
            "File exceeds the editor's safe size limit",
            "Файл превышает допустимый для редактора размер",
        ));
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(meta.len() as usize).map_err(|_| {
        invalid(
            "Insufficient memory for file",
            "Недостаточно памяти для открытия файла",
        )
    })?;
    reader.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(invalid(
            "File grew beyond the safe size limit",
            "Файл увеличился и превысил допустимый размер",
        ));
    }
    Ok(bytes)
}

#[allow(dead_code)]
pub fn open(path: &Path) -> io::Result<Tab> {
    let path = std::path::absolute(path)?;
    let raw = read_limited(&path, MAX_DOCUMENT)?;
    decode_document(path, raw)
}

fn decode_document(path: PathBuf, raw: Vec<u8>) -> io::Result<Tab> {
    decode_checked(path, raw, || Ok(()))
}

fn decode_checked(
    path: PathBuf,
    raw: Vec<u8>,
    check: impl Fn() -> io::Result<()>,
) -> io::Result<Tab> {
    check()?;
    let bytes = raw.len() as u64;
    let checksum = checksum(0, &raw);
    check()?;
    let (text, encoding) = codec::decode(raw)?;
    check()?;
    let (text, eol, mixed) = codec::for_edit(text);
    check()?;
    Ok(Tab {
        path: Some(path),
        text: text.into(),
        encoding,
        eol,
        stamp: Some(Stamp {
            bytes,
            checksum,
            eol,
            mixed: Arc::new(mixed),
        }),
        ..Tab::default()
    })
}

/// Only use overwrite=true after the user has agreed to replace a conflicting file.
/// Errors leave the Tab untouched and the caller must keep unsaved edits open.
pub fn save(tab: &mut Tab, path: &Path, overwrite: bool) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    let previous = if tab.path.as_deref() == Some(path.as_path()) {
        tab.stamp.as_ref()
    } else {
        None
    };
    let mixed = tab
        .stamp
        .as_ref()
        .filter(|s| s.eol == tab.eol)
        .map_or(&[][..], |s| s.mixed.as_slice());
    let (text, keep) = codec::for_disk(&tab.text, tab.eol, mixed);
    let data = codec::encode(&text, tab.encoding)?;
    if data.len() > MAX_DOCUMENT {
        return Err(invalid(
            "File exceeds 128 MiB and cannot be reopened safely",
            "Файл больше 128 МиБ. Редактор не сможет безопасно открыть его снова",
        ));
    }
    let stamp = Stamp {
        bytes: data.len() as u64,
        checksum: checksum(0, &data),
        eol: tab.eol,
        mixed: if keep {
            tab.stamp
                .as_ref()
                .map_or_else(|| Arc::new(Vec::new()), |s| Arc::clone(&s.mixed))
        } else {
            Arc::new(Vec::new())
        },
    };
    atomic::write(
        &path,
        &data,
        atomic::Target::Document {
            previous,
            overwrite,
        },
    )?;
    tab.path = Some(path);
    tab.dirty = false;
    tab.stamp = Some(stamp);
    Ok(())
}

#[cfg(test)]
#[path = "storage/cases.rs"]
mod tests;
