//! folio follows the Windows display language, not the keyboard or region.
use std::{borrow::Cow, ffi::c_void, io, ptr::null};

#[link(name = "kernel32")]
extern "system" {
    fn FormatMessageW(
        flags: u32,
        src: *const c_void,
        id: u32,
        lang: u32,
        buffer: *mut u16,
        count: u32,
        args: *const c_void,
    ) -> u32;
    #[cfg(feature = "ui-language-test")]
    fn LocaleNameToLCID(name: *const u16, flags: u32) -> u32;
}

fn russian_id(lang: u16) -> bool {
    lang & 0x03ff == 0x19
}

pub fn russian() -> bool {
    // Only QA builds allow test-only locale injection into isolated profiles.
    #[cfg(feature = "ui-language-test")]
    if std::env::var_os("FOLIO_PROFILE").is_some_and(|p| std::path::Path::new(&p).is_absolute()) {
        if let Ok(name) = std::env::var("FOLIO_QA_UI_LANGUAGE") {
            let v = crate::win::wide(&name);
            return russian_id(unsafe { LocaleNameToLCID(v.as_ptr(), 0x0800_0000) } as u16);
        }
    }
    // GetUserDefaultUILanguage selects the display language under user UI policy.
    russian_id(unsafe { crate::win::GetUserDefaultUILanguage() })
}

pub fn describe(err: &io::Error, ru: bool) -> Cow<'_, str> {
    if let Some(s) = crate::storage::problem_text(err, ru) {
        return Cow::Borrowed(s);
    }
    if let Some(code) = err.raw_os_error() {
        let mut text = [0u16; 512];
        // Require the selected language and ignore insert specifications.
        let n = unsafe {
            FormatMessageW(
                0x1000 | 0x0200,
                null(),
                code as u32,
                if ru { 0x0419 } else { 0x0409 },
                text.as_mut_ptr(),
                text.len() as u32,
                null(),
            )
        };
        if n != 0 {
            let text = String::from_utf16_lossy(&text[..n as usize]);
            let text = text.trim();
            if !text.is_empty() && !text.contains("%1") {
                return Cow::Owned(format!("{text} ({code})"));
            }
        }
        let label = if ru {
            "Ошибка Windows"
        } else {
            "Windows error"
        };
        return Cow::Owned(format!("{label} {code}"));
    }
    Cow::Owned(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_primary_id_selects_russian_and_otherwise_english() {
        assert!(russian_id(0x0419)); // ru-RU
        for lang in [0x0409, 0x0809, 0x0407, 0x1400, 0] {
            assert!(!russian_id(lang));
        }
    }
    #[test]
    fn localizes_folio_errors_without_changing_io_kind() {
        let e = crate::storage::problem(
            io::ErrorKind::InvalidData,
            "Invalid file",
            "Не удалось прочитать файл",
        );
        assert_eq!(describe(&e, false), "Invalid file");
        assert_eq!(describe(&e, true), "Не удалось прочитать файл");
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert_eq!(e.to_string(), "Invalid file");
        for ru in [false, true] {
            let e = io::Error::from_raw_os_error(5);
            let s = describe(&e, ru);
            assert!(s.ends_with("(5)") || s.ends_with(" 5"));
            assert_eq!(s.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')), ru);
        }
    }
}
