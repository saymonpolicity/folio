//! Same-directory, flushed writes. Never truncate the destination in place.
use super::{checksum, invalid, problem, Stamp};
use std::{
    collections::hash_map::RandomState,
    fs::{self, File, OpenOptions},
    hash::{BuildHasher, Hasher},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub(super) enum Target<'a> {
    Session,
    Document {
        previous: Option<&'a Stamp>,
        overwrite: bool,
    },
}

fn conflict() -> io::Error {
    problem(
        ErrorKind::AlreadyExists,
        "The file already exists or changed outside the editor.",
        "Файл уже существует или изменился вне редактора.",
    )
}

// Keep a handle denying in-place writes until ReplaceFileW completes. A process
// replacing the name by rename is a separate race; this isn't a distributed lock.
fn check_destination(
    path: &Path,
    previous: Option<&Stamp>,
    overwrite: bool,
) -> io::Result<Option<File>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if previous.is_some() && !overwrite {
                return Err(conflict());
            }
            return Ok(None);
        }
        other => other?,
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(invalid(
            "Use Save As with a regular file, not a symbolic link or directory.",
            "Используйте «Сохранить как» и выберите обычный файл, а не ссылку или папку.",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid(
                "Choose a regular file, not a reparse point.",
                "Выберите обычный файл, а не специальную ссылку файловой системы.",
            ));
        }
    }
    if meta.permissions().readonly() {
        return Err(problem(
            ErrorKind::PermissionDenied,
            "Read-only file. Use Save As.",
            "Файл доступен только для чтения. Используйте «Сохранить как».",
        ));
    }
    if previous.is_none() && !overwrite {
        return Err(conflict());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1 | 4); // FILE_SHARE_READ | FILE_SHARE_DELETE
    }
    let mut file = options.open(path)?;
    if !overwrite {
        let old = previous.ok_or_else(conflict)?;
        if file.metadata()?.len() != old.bytes {
            return Err(conflict());
        }
        let mut hash = 0;
        let mut chunk = [0; 32 * 1024];
        loop {
            let n = file.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            hash = checksum(hash, &chunk[..n]);
        }
        if hash != old.checksum {
            return Err(conflict());
        }
    }
    Ok(Some(file))
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn write(path: &Path, bytes: &[u8], kind: Target<'_>) -> io::Result<()> {
    write_with(path, kind, |file| file.write_all(bytes))
}

pub(super) fn write_with(
    path: &Path,
    kind: Target<'_>,
    emit: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        invalid(
            "Missing parent directory",
            "Не найдена папка для сохранения",
        )
    })?;
    let id = RandomState::new().build_hasher().finish();
    let temp = dir.join(format!(".folio-{id:016x}.tmp"));
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&temp)?;
    let temp = Temp(temp);
    emit(&mut file)?;
    file.sync_all()?;
    drop(file);

    match kind {
        Target::Session => commit::rename(&temp.0, path, true),
        Target::Document {
            previous,
            overwrite,
        } => {
            let current = check_destination(path, previous, overwrite)?;
            if current.is_some() {
                commit::replace(&temp.0, path)
            } else {
                commit::rename(&temp.0, path, false)
            }
        }
    }
}

#[cfg(windows)]
mod commit {
    use super::{fs, invalid, io, problem, Path};
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr::null_mut};
    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(
            original: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut c_void,
            reserved: *mut c_void,
        ) -> i32;
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let mut s: Vec<u16> = path.as_os_str().encode_wide().collect();
        if s.contains(&0) {
            return Err(invalid(
                "Path contains NUL",
                "В пути к файлу есть нулевой символ",
            ));
        }
        s.push(0);
        Ok(s)
    }
    pub(super) fn rename(temp: &Path, path: &Path, replace: bool) -> io::Result<()> {
        let (src, dst) = (wide(temp)?, wide(path)?);
        let flags = 8 | u32::from(replace); // MOVEFILE_WRITE_THROUGH [+ REPLACE_EXISTING]
        if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), flags) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    pub(super) fn replace(temp: &Path, path: &Path) -> io::Result<()> {
        // Preserve the existing ACL and alternate streams, using a backup to
        // avoid losing the old name on ERROR_UNABLE_TO_MOVE_REPLACEMENT.
        let backup = temp.with_extension("bak");
        if backup.try_exists()? {
            return Err(invalid(
                "Temporary backup name already taken",
                "Имя временной резервной копии уже занято",
            ));
        }
        let (src, dst, bak) = (wide(temp)?, wide(path)?, wide(&backup)?);
        let ok = unsafe {
            ReplaceFileW(
                dst.as_ptr(),
                src.as_ptr(),
                bak.as_ptr(),
                0,
                null_mut(),
                null_mut(),
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if backup.try_exists().unwrap_or(true) {
                if matches!(path.try_exists(), Ok(false)) && rename(&backup, path, false).is_ok() {
                    return Err(error);
                }
                let code = error.raw_os_error().unwrap_or(0);
                return Err(problem(
                    error.kind(),
                    format!("Save failed (Windows error {code}). Check the original backup at {}", backup.display()),
                    format!("Не удалось сохранить файл (ошибка Windows {code}). Проверьте резервную копию: {}", backup.display()),
                ));
            }
            return Err(error);
        }
        let _ = fs::remove_file(backup);
        Ok(())
    }
}

#[cfg(not(windows))]
mod commit {
    use super::{fs, io, Path};
    pub(super) fn rename(temp: &Path, path: &Path, replace: bool) -> io::Result<()> {
        if replace {
            fs::rename(temp, path)
        } else {
            fs::hard_link(temp, path)
        }
    }
    pub(super) fn replace(temp: &Path, path: &Path) -> io::Result<()> {
        fs::set_permissions(temp, fs::metadata(path)?.permissions())?;
        fs::rename(temp, path)
    }
}
