//! Windows-only candidate regression. Use this harness with a build made with
//! --features fast-plain-editor. Exercises our child only; no clipboard/desktop.
#![allow(dead_code)]
#[path = "../src/storage.rs"]
mod storage;
mod storage_gui;
use std::{env,fs,path::Path};
use storage_gui::*;

fn sample(utf16: bool, s: &str) -> Vec<u8> {
    let lf = s.replace("\r\n", "\n");
    if utf16 {
        std::iter::once(0xfeffu16).chain(lf.encode_utf16())
            .flat_map(u16::to_le_bytes).collect()
    } else {lf.into_bytes()}
}
fn plain_rich(run: &TestChild, h: Hwnd) {
    assert_eq!(run.active_class("RICHEDIT50W"),h);
    assert_eq!(run.send(h,0x45a,0,0)&1,1,"native plain-text mode");
}

fn verify(exe: &Path, utf16: bool) {
    let forge = Profile::create();
    let (doc, _) = forge.paths();
    let row = "ABC \u{0416}\u{0435}\u{0440} \u{0639}\u{0631}\u{0628}\u{064a} \
               \u{6f22}\u{1f642} e\u{301}\t 0123456789\r\n";
    // Leading RTF-like text stays literal; Unicode, leading and trailing EOL
    // verify that import and export preserve user text rather than formatting it.
    let prefix = format!("{{\\rtf1 not formatted}}\r\n{}",row.repeat(3100));
    let keyword = "MARK-FIND-HERE";
    let tail = format!("\r\n{}\r\n",row.repeat(2500));
    let before = format!("{prefix}{keyword}{tail}");
    assert!(before.len()>128*1024 && prefix.encode_utf16().count()>65535);
    let original = sample(utf16,&before);
    fs::write(&doc,&original).unwrap();
    fs::write(forge.0.join("settings.ini"),"wrap=1\ntheme=2\nspelling=0\n").unwrap();

    let run = TestChild::launch(exe, &forge.0, &[&doc]);
    let h = run.expect(&before);
    plain_rich(&run,h);
    run.command(40005);
    let panel = run.child(run.main, "folio.Panel.v1", 102);
    let needle = run.child(panel, "EDIT", 103);
    run.set_input(needle,keyword);
    run.command(40014);
    run.command(40016);
    let edited = format!("{prefix}Z{tail}");
    run.send(h,0x0102,'Z' as usize,1);
    run.expect(&edited);
    run.command(40019); // theme update must not steal undo
    assert_ne!(run.send(h,0x0304,0,0),0,"type undo after theme switch");
    run.expect(&before);
    assert_eq!(fs::read(&doc).unwrap(),original);

    run.command(40005);
    let panel = run.child(run.main, "folio.Panel.v1", 102);
    let needle = run.child(panel,"EDIT",103);
    run.set_input(needle,keyword);
    run.command(40014);
    run.command(40016);
    run.send(h,0x0102,'Z' as usize,1);
    run.expect(&edited);
    run.command(SAVE);
    let saved = sample(utf16,&edited);
    assert_eq!(fs::read(&doc).unwrap(),saved,"explicit Save retains its actual encoding and LF");

    let c = prefix.encode_utf16().count() as u32;
    let native_c = (c as usize - prefix.bytes().filter(|&b| b == b'\r').count()) as u32;
    // EM_SETSEL has scalar parameters and remains safe across process boundaries.
    run.send(h,0xb1,native_c as usize,(native_c+1) as isize);
    run.command(40008); // nowrap, back to classic EDIT
    let classic = run.expect(&edited);
    assert_eq!(run.active_class("EDIT"),classic,"nowrap remains native and full");
    run.command(40008); // wrap, return to streaming without losing selection
    let h = run.expect(&edited);
    plain_rich(&run,h);
    run.send(h,0x0102,'Y' as usize,1);
    let draft=format!("{prefix}Y{tail}");
    run.expect(&draft);
    run.send(h,0xb1,native_c as usize,(native_c+1) as isize);
    run.close();
    let session=forge.restore();
    assert_eq!(session.active,0);
    assert_eq!(session.tabs[0].selection,(c,c+1),"session stores full UTF-16/CRLF offsets");
    assert!(session.tabs[0].dirty);
    assert_eq!(&*session.tabs[0].text,draft);
    assert_eq!(fs::read(&doc).unwrap(),saved,"checkpoint must not rewrite original");
    let again=TestChild::launch(exe,&forge.0,&[]);
    let h=again.expect(&draft);
    plain_rich(&again,h);
    again.send(h,0x0102,'W' as usize,1);
    again.expect(&format!("{prefix}W{tail}"));
    // Exercise the bounded prefix path inside the first CRLF-delimited rows
    // and beyond a supplementary-plane character, while the file is large.
    let c0 = draft.match_indices('\n').nth(2).map(|(i,_)| i+1).unwrap();
    let eol = &draft[..c0];
    let raw = eol.encode_utf16().count() - eol.bytes().filter(|&b| b==b'\r').count();
    again.send(h,0xb1,raw,raw as isize);
    again.close();
    let restored=forge.restore();
    let canonical = eol.encode_utf16().count() as u32;
    assert_eq!(restored.tabs[0].selection,(canonical,canonical),"checkpoint's short prefix maps CRLF to full UTF-16 offsets");
    assert_eq!(&*restored.tabs[0].text,format!("{prefix}W{tail}"));
    assert_eq!(fs::read(&doc).unwrap(),saved);
    println!("PASS utf16={utf16} lossless import, literal RTF, Unicode, find and selection past 64 Ki, Undo after theme, Save LF/encoding, wrap round-trip and draft restore");
}
fn main() {
    let exe=fs::canonicalize(env::args_os().nth(1).expect("folio.exe")).unwrap();
    verify(&exe,false);
    verify(&exe,true);
}
