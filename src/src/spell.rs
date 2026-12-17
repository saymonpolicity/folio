//! Optional local Windows spelling (SpellCheck.h). No Add, Ignore, AutoCorrect,
//! dictionary registration, network calls or third-party runtime dependencies.
//! The factory is activated only on a real request. No COM pointer crosses threads.
//! System reference: https://learn.microsoft.com/windows/win32/api/spellcheck/
use std::{ffi::c_void, marker::PhantomData, ptr::null_mut};

type Raw = *mut c_void;
type Hr = i32;
type TextCall = unsafe extern "system" fn(Raw, *const u16, *mut Raw) -> Hr;
type GetNumber = unsafe extern "system" fn(Raw, *mut u32) -> Hr;
type Init = unsafe extern "system" fn(Raw, u32) -> Hr;
type Uninit = unsafe extern "system" fn();
type Create = unsafe extern "system" fn(*const Guid, Raw, u32, *const Guid, *mut Raw) -> Hr;
type Free = unsafe extern "system" fn(Raw);

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, reserved: Raw, flags: u32) -> Raw;
    fn GetProcAddress(module: Raw, name: *const u8) -> Raw;
    fn FreeLibrary(module: Raw) -> i32;
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const CLSID: Guid = Guid(
    0x7ab36653,
    0x1796,
    0x484b,
    [0xbd, 0xfa, 0xe7, 0x4f, 0x1d, 0xb7, 0xc1, 0xdc],
);
const IID: Guid = Guid(
    0x8e018a9d,
    0x2415,
    0x4677,
    [0xbf, 0x08, 0x79, 0x4e, 0xa6, 0x1f, 0x94, 0xbb],
);

// Only use the vtable prefixes required by the documented interfaces.
#[repr(C)]
struct Unknown {
    query: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(Raw) -> u32,
}
#[repr(C)]
struct Factory {
    base: Unknown,
    languages: usize,
    supported: unsafe extern "system" fn(Raw, *const u16, *mut i32) -> Hr,
    create: TextCall,
}
#[repr(C)]
struct Checker {
    base: Unknown,
    tag: usize,
    check: TextCall,
    suggest: TextCall,
}
#[repr(C)]
struct EnumErrors {
    base: Unknown,
    next: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
struct ErrorInfo {
    base: Unknown,
    start: GetNumber,
    length: GetNumber,
    action: GetNumber,
    replacement: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
}
#[repr(C)]
struct Strings {
    base: Unknown,
    next: unsafe extern "system" fn(Raw, u32, *mut *mut u16, *mut u32) -> Hr,
}

struct Obj<'a, T>(Raw, PhantomData<&'a T>);
impl<'a, T> Obj<'a, T> {
    // SAFETY: obj is an owned reference to exactly the T ABI specified above.
    unsafe fn own(hr: Hr, obj: Raw) -> Option<Self> {
        (hr >= 0 && !obj.is_null()).then(|| Self(obj, PhantomData))
    }
    fn vt(&self) -> &T {
        unsafe { &**self.0.cast::<*const T>() }
    }
}
impl<T> Drop for Obj<'_, T> {
    fn drop(&mut self) {
        unsafe {
            let u = &**self.0.cast::<*const Unknown>();
            (u.release)(self.0);
        }
    }
}
struct Library(Raw);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
struct Ole {
    _library: Library,
    uninit: Uninit,
    create: Create,
    free: Free,
}
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { (self.uninit)() }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
impl Ole {
    fn start() -> Option<Self> {
        unsafe {
            let dll = LoadLibraryExW(wide("ole32.dll").as_ptr(), null_mut(), 0x800); // SEARCH_SYSTEM32 only
            if dll.is_null() {
                return None;
            }
            let library = Library(dll);
            macro_rules! proc {
                ($name:literal,$ty:ty) => {{
                    let p = GetProcAddress(dll, concat!($name, "\0").as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<Raw, $ty>(p)
                }};
            }
            let init = proc!("CoInitializeEx", Init);
            let uninit = proc!("CoUninitialize", Uninit);
            let create = proc!("CoCreateInstance", Create);
            let free = proc!("CoTaskMemFree", Free);
            let mut hr = init(null_mut(), 0); // Dedicated checker threads use the MTA.
            if hr == 0x80010106u32 as i32 {
                hr = init(null_mut(), 2)
            }
            if hr < 0 {
                return None;
            }
            // Both S_OK and S_FALSE are balanced by one CoUninitialize.
            Some(Self {
                _library: library,
                uninit,
                create,
                free,
            })
        }
    }
    fn factory(&self) -> Option<Obj<'_, Factory>> {
        let mut p = null_mut();
        unsafe {
            let hr = (self.create)(&CLSID, null_mut(), 1, &IID, &mut p); // CLSCTX_INPROC_SERVER
            Obj::own(hr, p)
        }
    }
    // The API returns an allocated, terminated UTF-16 string. Free even on
    // invalid UTF-16, and keep control characters out of menu items.
    fn take_string(&self, p: *mut u16) -> Option<String> {
        if p.is_null() {
            return None;
        }
        unsafe {
            let len = (0..=256).find(|&i| *p.add(i) == 0);
            let s = len.and_then(|n| String::from_utf16(std::slice::from_raw_parts(p, n)).ok());
            (self.free)(p.cast());
            s.filter(|v| !v.trim().is_empty() && !v.chars().any(char::is_control))
        }
    }
}
impl<'a> Obj<'a, Factory> {
    fn checker(&self, language: Lang) -> Option<Obj<'a, Checker>> {
        let tag = wide(language.tag());
        let mut supported = 0;
        let mut out = null_mut();
        unsafe {
            if (self.vt().supported)(self.0, tag.as_ptr(), &mut supported) < 0 || supported == 0 {
                return None;
            }
            let hr = (self.vt().create)(self.0, tag.as_ptr(), &mut out);
            Obj::own(hr, out)
        }
    }
}
impl<'a> Obj<'a, Checker> {
    fn check_units(&self, units: &[u16]) -> Option<Obj<'a, EnumErrors>> {
        if units.len() < 2 || units.last() != Some(&0) {
            return None;
        }
        let mut p = null_mut();
        unsafe {
            let hr = (self.vt().check)(self.0, units.as_ptr(), &mut p);
            Obj::own(hr, p)
        }
    }
    fn suggestions(
        &self,
        api: &Ole,
        word: &str,
        units: &[u16],
        out: &mut Vec<String>,
    ) -> Option<()> {
        let mut raw = null_mut();
        unsafe {
            let hr = (self.vt().suggest)(self.0, units.as_ptr(), &mut raw);
            let it: Obj<'_, Strings> = Obj::own(hr, raw)?;
            for _ in 0..16 {
                let mut p = null_mut();
                let mut fetched = 0;
                let status = (it.vt().next)(it.0, 1, &mut p, &mut fetched);
                if status < 0 {
                    return None;
                }
                if status != 0 || fetched == 0 {
                    break;
                }
                if let Some(s) = api.take_string(p) {
                    if s != word && !out.contains(&s) {
                        out.push(s)
                    }
                }
                if out.len() >= 5 {
                    break;
                }
            }
        }
        Some(())
    }
}
impl<'a> Obj<'a, EnumErrors> {
    // Ok(None) is the normal S_FALSE end-of-sequence, not a failed provider.
    fn next(&self) -> Result<Option<Obj<'a, ErrorInfo>>, ()> {
        let mut p = null_mut();
        unsafe {
            let hr = (self.vt().next)(self.0, &mut p);
            if hr == 1 {
                return Ok(None);
            }
            Obj::own(hr, p).map(Some).ok_or(())
        }
    }
}
impl Obj<'_, ErrorInfo> {
    fn range(&self) -> Option<(u32, u32, u32)> {
        let (mut a, mut n, mut action) = (0, 0, 0);
        let v = self.vt();
        unsafe {
            if (v.start)(self.0, &mut a) < 0
                || (v.length)(self.0, &mut n) < 0
                || (v.action)(self.0, &mut action) < 0
                || n == 0
            {
                return None;
            }
        }
        Some((a, a.checked_add(n)?, action))
    }
    fn replacement(&self, api: &Ole) -> Option<String> {
        let mut p = null_mut();
        if unsafe { (self.vt().replacement)(self.0, &mut p) } < 0 {
            return None;
        }
        api.take_string(p)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Lang {
    English,
    Russian,
}
impl Lang {
    fn tag(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Russian => "ru-RU",
        }
    }
}
fn language(word: &str) -> Option<Lang> {
    if word.is_empty() || word.len() > 128 {
        return None;
    }
    let mut found = None;
    let mut joined = false;
    for ch in word.chars() {
        let lang = match ch {
            'a'..='z' | 'A'..='Z' => Lang::English,
            'А'..='я' | 'ё' | 'Ё' => Lang::Russian,
            '-' | '\'' | '’' if found.is_some() && !joined => {
                joined = true;
                continue;
            }
            _ => return None,
        };
        if found.is_some_and(|prev| prev != lang) {
            return None;
        }
        found = Some(lang);
        joined = false;
    }
    if joined {
        None
    } else {
        found
    }
}

// Keep Windows indexes identical to the unmasked text (including CRLF and
// supplementary characters). Only supported individual words go to the checker.
fn mask(text: &str, wanted: Lang) -> Option<Vec<u16>> {
    let mut encoded = Vec::with_capacity(text.len().min(32768));
    let mut has_words = false;
    fn sep(c: char) -> bool {
        !c.is_alphanumeric() && !matches!(c, '_' | '-' | '\'' | '’')
    }
    for group in text.split_inclusive(char::is_whitespace) {
        if group.contains(['@', '/', '\\']) {
            encoded.extend(group.encode_utf16().map(|_| 32));
            continue;
        }
        for chunk in group.split_inclusive(sep) {
            let word = chunk.trim_end_matches(sep);
            if language(word) == Some(wanted) {
                encoded.extend(word.encode_utf16());
                encoded.extend(chunk[word.len()..].encode_utf16().map(|_| 32));
                has_words = true;
            } else {
                encoded.extend(chunk.encode_utf16().map(|_| 32));
            }
        }
    }
    has_words.then_some(encoded)
}

use std::{
    sync::{
        mpsc::{sync_channel, Receiver, SyncSender, TrySendError},
        Mutex,
    },
    time::Duration,
};

type Ranges = Vec<(u32, u32)>;
enum Job {
    Choose(String, Lang, SyncSender<Option<Vec<String>>>),
    Scan(String, SyncSender<Ranges>),
}
static SERVICE: Mutex<Option<SyncSender<Job>>> = Mutex::new(None);

fn post(job: Job) -> Option<()> {
    let mut shared = SERVICE.lock().ok()?;
    let pending = match shared.as_ref() {
        None => job,
        Some(sender) => match sender.try_send(job) {
            Ok(()) => return Some(()),
            Err(TrySendError::Full(_)) => return None,
            Err(TrySendError::Disconnected(old)) => old,
        },
    };
    let (tx, rx) = sync_channel(4);
    tx.try_send(pending).ok()?;
    std::thread::Builder::new()
        .name("notepad-dictionaries".into())
        .spawn(move || run(rx))
        .ok()?;
    *shared = Some(tx);
    Some(())
}

fn next_job(rx: &Receiver<Job>) -> Option<Job> {
    if let Ok(work) = rx.recv_timeout(Duration::from_secs(8)) {
        return Some(work);
    }
    // Close the idle channel under the same lock as post(). If a request
    // arrived between timeout and lock acquisition, process it rather than
    // discarding it at the idle boundary.
    let mut shared = SERVICE.lock().ok()?;
    if let Ok(work) = rx.try_recv() {
        return Some(work);
    }
    *shared = None;
    None
}

fn run(rx: Receiver<Job>) {
    let Some(api) = Ole::start() else { return };
    let Some(factory) = api.factory() else { return };
    let mut dictionaries = Dictionaries {
        loaded: [None, None],
        factory,
    };
    while let Some(request) = next_job(&rx) {
        match request {
            Job::Choose(word, lang, reply) => {
                let result = dictionaries
                    .get(lang)
                    .and_then(|checker| find_suggestions(&api, checker, &word));
                drop(word);
                if result.is_none() {
                    dictionaries.loaded[lang as usize] = None
                }
                let _ = reply.send(result);
            }
            Job::Scan(input, reply) => {
                let result = dictionaries.scan(&input);
                drop(input);
                let _ = reply.send(result);
            }
        }
    }
    // Objects are released on their original thread, before CoUninitialize.
}

/// A bounded, on-demand worker retains only the two checker objects, never
/// queries, documents, answers, or mutable user dictionaries. No process-wide TLS.
struct Dictionaries<'a> {
    loaded: [Option<Obj<'a, Checker>>; 2],
    factory: Obj<'a, Factory>,
}
impl<'a> Dictionaries<'a> {
    fn get(&mut self, lang: Lang) -> Option<&Obj<'a, Checker>> {
        let slot = &mut self.loaded[lang as usize];
        if slot.is_none() {
            *slot = self.factory.checker(lang)
        }
        slot.as_ref()
    }
    fn scan(&mut self, text: &str) -> Ranges {
        let mut out = Vec::new();
        for lang in [Lang::English, Lang::Russian] {
            let Some(mut data) = mask(text, lang) else {
                continue;
            };
            let Some(checker) = self.get(lang) else {
                continue;
            };
            // Short batches, never cutting a word. Reuse a separator as the NUL
            // terminator; the language mask is private to this particular call.
            let size = data.len();
            data.push(0);
            let mut start = 0;
            while start < size && out.len() < 512 {
                while start < size && data[start] == 32 {
                    start += 1
                }
                if start == size {
                    break;
                }
                let mut end = (start + 4096).min(size);
                while end < size && data[end] != 32 {
                    end += 1
                }
                data[end] = 0;
                if let Some(item) = checker.check_units(&data[start..=end]) {
                    for _ in 0..512 {
                        let Ok(Some(err)) = item.next() else { break };
                        let Some((a, b, action)) = err.range() else {
                            continue;
                        };
                        // 1 = suggestions, 2 = replace; ignore repeated-word
                        // deletions that may be artifacts of masking other scripts.
                        if matches!(action, 1 | 2) && b as usize <= end - start {
                            out.push((start as u32 + a, start as u32 + b));
                            if out.len() == 512 {
                                break;
                            }
                        }
                    }
                }
                start = end + 1;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn find_suggestions(api: &Ole, checker: &Obj<'_, Checker>, word: &str) -> Option<Vec<String>> {
    let units = wide(word);
    let list = checker.check_units(&units)?;
    let mut result = Vec::new();
    if let Some(err) = list.next().ok()? {
        let (start, end, action) = err.range()?;
        // Never replace a whole compound by a suggestion for just one half.
        if start == 0 && end as usize == units.len() - 1 && matches!(action, 1 | 2) {
            if action == 2 {
                if let Some(s) = err.replacement(api).filter(|s| s != word) {
                    result.push(s)
                }
            }
            if checker
                .suggestions(api, word, &units, &mut result)
                .is_none()
                && result.is_empty()
            {
                return None;
            }
        }
    }
    Some(result)
}

/// None: not a single supported word, no dictionary, an error or a busy service.
/// Some(empty): no usable replacements. Never apply a suggestion automatically.
pub fn check(word: &str) -> Option<Vec<String>> {
    let lang = language(word)?;
    let (tx, rx) = sync_channel(1);
    post(Job::Choose(word.to_owned(), lang, tx))?;
    rx.recv_timeout(Duration::from_millis(700)).ok()?
}

/// UTF-16 half-open ranges, relative to the unmodified source. Call off the UI thread.
pub fn errors(text: &str) -> Ranges {
    if text.len() > 256 * 1024
        || text.contains('\0')
        || !text
            .chars()
            .any(|c| matches!(c,'a'..='z'|'A'..='Z'|'А'..='я'|'ё'|'Ё'))
    {
        return vec![];
    }
    let (tx, rx) = sync_channel(1);
    if post(Job::Scan(text.to_owned(), tx)).is_none() {
        return vec![];
    }
    rx.recv_timeout(Duration::from_secs(6)).unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_filter_and_utf16_offsets() {
        assert_eq!(language("привет"), Some(Lang::Russian));
        assert_eq!(language("don't"), Some(Lang::English));
        assert_eq!(language("кто-то"), Some(Lang::Russian));
        for s in [
            "",
            "aа",
            "😀",
            "\0",
            "hello world",
            "123",
            "doc.txt",
            "@example",
            "中",
            "abc_1",
            "-first",
            "end-",
        ] {
            assert_eq!(check(s), None);
        }
        let s = "🐟\r\nHello, привет! https://example.invalid user@example.test";
        for (lang, word) in [(Lang::English, "Hello"), (Lang::Russian, "привет")] {
            let m = mask(s, lang).unwrap();
            assert_eq!(m.len(), s.encode_utf16().count());
            assert_eq!(String::from_utf16(&m).unwrap().trim(), word);
            let pos = s[..s.find(word).unwrap()].encode_utf16().count();
            assert_eq!(m.iter().position(|&x| x != 32), Some(pos));
        }
        assert!(errors("").is_empty());
        assert!(errors("abc\0def").is_empty());
    }
    #[test]
    fn installed_dictionaries_on_synthetic_text() {
        let api = Ole::start().expect("Windows COM could not initialize");
        let factory = api
            .factory()
            .expect("Windows SpellChecking factory unavailable");
        let mut tested = 0;
        let text = "🐟\r\nhello helllo, привет приввет.";
        let marks = errors(text);
        println!("mixed ranges {marks:?}");
        for (lang, correct, bad) in [
            (Lang::English, "hello", "helllo"),
            (Lang::Russian, "привет", "приввет"),
        ] {
            if factory.checker(lang).is_none() {
                println!(
                    "No {} dictionary; skipped provider-specific assertions",
                    lang.tag()
                );
                assert_eq!(check(bad), None);
                continue;
            }
            tested += 1;
            let suggestions = check(bad).expect("Check/Suggest failed");
            println!("{}: {bad} => {suggestions:?}", lang.tag());
            assert!(check(correct).unwrap().is_empty());
            assert!(!suggestions.is_empty() && suggestions.len() <= 5);
            assert!(suggestions.iter().all(|s| s != bad && !s.is_empty()));
            let start = text[..text.find(bad).unwrap()].encode_utf16().count() as u32;
            assert!(marks.contains(&(start, start + bad.encode_utf16().count() as u32)));
        }
        assert!(tested > 0, "No en-US or ru-RU spell checker installed");
        assert!(errors("hello привет").is_empty());
    }
    #[test]
    fn thread_and_batch_boundary() {
        let t = std::thread::spawn(|| {
            let mut s = String::from("hello ");
            s.push_str(&" ".repeat(4089));
            s.push_str("helllo hello");
            if check("helllo").is_some() {
                assert_eq!(errors(&s), vec![(4095, 4101)])
            }
        });
        t.join().unwrap();
    }
}
