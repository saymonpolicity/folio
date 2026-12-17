//! Optional, local Windows spell checking. No background work or COM on
//! default startup. A correction is applied only against the identical word.
use crate::{
    app::App,
    editing::bounds,
    popup::{self, Cmd, Row},
    rich, spell,
    win::*,
};
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, TryRecvError},
};
const LIMIT: i32 = 24576;
#[derive(Default)]
struct Request {
    h: H,
    range: (u32, u32),
    word: String,
    items: Vec<String>,
}
#[derive(Default)]
struct Screen {
    h: H,
    marks: Vec<(u32, u32)>,
    request: Request,
    generation: u64,
    worker: Option<(u64, Receiver<Vec<(u32, u32)>>)>,
}
thread_local! {static STATE:RefCell<Screen>=RefCell::new(Screen::default());}
fn word_at(s: &str, ix: u32) -> Option<((u32, u32), &str)> {
    let mut begin = 0;
    let mut count = 0;
    let mut start = 0;
    let mut prev_letter = false;
    let mut chars = s.char_indices().chain(Some((s.len(), ' '))).peekable();
    while let Some((byte, c)) = chars.next() {
        let joiner = matches!(c, '\'' | '\u{2019}' | '-')
            && prev_letter
            && chars.peek().is_some_and(|(_, n)| n.is_alphabetic());
        prev_letter = c.is_alphabetic();
        if !prev_letter && !joiner {
            if start <= ix && ix <= count && (2..=60).contains(&(count - start)) {
                return Some(((start, count), &s[begin..byte]));
            }
            begin = byte + c.len_utf8();
            start = count + c.len_utf16() as u32;
        }
        if count > ix && start > ix {
            break;
        }
        count += c.len_utf16() as u32;
    }
    None
}
fn cursor(h: H, at: Point, keyboard: bool, s: &str) -> u32 {
    if keyboard {
        return selection(h).0;
    }
    let mut pt = at;
    unsafe {
        ScreenToClient(h, &mut pt);
    }
    if rich::is_rich(h) {
        let n = send(h, 0xd7, 0, &pt as *const _ as isize).max(0) as usize;
        let off = s
            .encode_utf16()
            .filter(|&c| c != 13)
            .take(n)
            .filter(|&c| c == 10)
            .count();
        (n + off) as u32
    } else {
        (send(
            h,
            0xd7,
            0,
            (pt.x as u16 as isize) | ((pt.y as u16 as isize) << 16),
        ) & 0xffff) as _
    }
}
impl App {
    pub fn proof_changed(&self) {
        let h = self.edit();
        STATE.with(|state| {
            let mut s = state.borrow_mut();
            s.generation = s.generation.wrapping_add(1);
            if !s.marks.is_empty() {
                s.marks.clear();
                if !s.h.is_null() {
                    redraw(s.h)
                }
            }
            s.h = h;
            s.request = Request::default();
        });
        unsafe {
            KillTimer(self.h, 6);
        }
        if self.prefs.spelling
            && !h.is_null()
            && (2..=LIMIT).contains(&unsafe { GetWindowTextLengthW(h) })
        {
            unsafe {
                SetTimer(self.h, 6, 470, NIL);
            }
        }
    }
    pub fn proof_start(&self) {
        unsafe {
            KillTimer(self.h, 6);
        }
        let h = self.edit();
        if !self.prefs.spelling || h.is_null() || unsafe { GetWindowTextLengthW(h) } > LIMIT {
            return;
        }
        let data = text(h);
        if data.is_empty() {
            return;
        }
        let formatted = rich::is_rich(h);
        STATE.with(|state| {
            let mut s = state.borrow_mut();
            if s.worker.is_some() {
                unsafe {
                    SetTimer(self.h, 6, 230, NIL);
                }
                return;
            }
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("notepad-spelling".to_owned())
                .spawn(move || {
                    let mut marks = spell::errors(&data);
                    marks.truncate(512);
                    if formatted {
                        let cr: Vec<_> = data
                            .encode_utf16()
                            .enumerate()
                            .filter_map(|(i, n)| (n == 13).then_some(i as u32))
                            .collect();
                        for (a, b) in &mut marks {
                            *a -= cr.partition_point(|p| *p < *a) as u32;
                            *b -= cr.partition_point(|p| *p < *b) as u32;
                        }
                    }
                    let _ = tx.send(marks);
                })
                .is_ok()
            {
                s.worker = Some((s.generation, rx));
                unsafe {
                    SetTimer(self.h, 7, 90, NIL);
                }
            }
        });
    }
    pub fn proof_poll(&self) {
        STATE.with(|state| {
            let mut s = state.borrow_mut();
            let Some((epoch, rx)) = s.worker.take() else {
                unsafe {
                    KillTimer(self.h, 7);
                }
                return;
            };
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    s.worker = Some((epoch, rx));
                    return;
                }
                Ok(marks) if epoch == s.generation && s.h == self.edit() && self.prefs.spelling => {
                    s.marks = marks;
                    redraw(s.h)
                }
                _ => {}
            }
            unsafe {
                KillTimer(self.h, 7);
            }
        })
    }
    pub fn proof_menu(&self, point: Point, keyboard: bool) -> bool {
        if !self.prefs.spelling {
            return false;
        }
        let h = self.edit();
        if h.is_null() || unsafe { GetWindowTextLengthW(h) } > LIMIT {
            return false;
        }
        let data = text(h);
        let ix = cursor(h, point, keyboard, &data);
        let Some((range, word)) = word_at(&data, ix) else {
            return false;
        };
        let Some(mut items) = spell::check(word) else {
            return false;
        };
        items.retain(|s| s != word && !s.trim().is_empty() && !s.contains(['\0', '\r', '\n']));
        items.truncate(5);
        if items.is_empty() {
            return false;
        }
        let mut rows = items
            .iter()
            .enumerate()
            .map(|(i, s)| Row::new(Cmd::Correction(i), s.to_owned(), "", "\u{e8d7}"))
            .collect::<Vec<_>>();
        rows.push(Row::line());
        rows.push(Row::new(
            Cmd::EditMenu,
            self.tr("Изменить", "Edit"),
            "›",
            "",
        ));
        STATE.with(|state| {
            state.borrow_mut().request = Request {
                h,
                range,
                word: word.to_owned(),
                items,
            }
        });
        popup::open(
            self.h,
            self.tr("Правописание", "Spelling"),
            rows,
            point,
            self.dpi,
            self.dark,
            false,
        );
        true
    }
    pub fn proof_replace(&mut self, index: usize) {
        let req = STATE.with(|state| std::mem::take(&mut state.borrow_mut().request));
        let h = self.edit();
        if h != req.h || h.is_null() || !self.prefs.spelling {
            return;
        }
        let Some(word) = req.items.get(index) else {
            return;
        };
        let s = text(h);
        if s[bounds(&s, req.range)] != req.word {
            return;
        }
        select(h, req.range.0, req.range.1);
        replace(h, word);
        focus(h);
        self.changed(h);
    }
}

#[link(name = "gdi32")]
extern "system" {
    fn Polyline(h: H, p: *const Point, n: i32) -> i32;
    fn GetTextMetricsW(h: H, data: *mut i32) -> i32;
    fn GetTextExtentPoint32W(dc: H, s: *const u16, n: i32, size: *mut Point) -> i32;
}
fn pos(h: H, at: u32, rich: bool) -> Option<Point> {
    if rich {
        let mut p = Point {
            x: i32::MIN,
            y: i32::MIN,
        };
        send(h, 0xd6, &mut p as *mut _ as _, at as _);
        (p.x != i32::MIN && p.y != i32::MIN).then_some(p)
    } else {
        let xy = send(h, 0xd6, at as usize, 0);
        (xy != -1).then_some(Point { x: x(xy), y: y(xy) })
    }
}
/// Paint a separate, disposable underline. It cannot affect native undo,
/// selection, copied text or saved data. Never inspect an unrelated HWND.
pub fn paint(h: H, output: H) {
    STATE.with(|state| {
        let Ok(s) = state.try_borrow() else { return };
        if s.h != h || s.marks.is_empty() {
            return;
        }
        unsafe {
            let dc = if output.is_null() { GetDC(h) } else { output };
            if dc.is_null() {
                return;
            }
            let rich = rich::is_rich(h);
            let area = client(h);
            let d = GetDpiForWindow(h).max(96);
            let pen = CreatePen(0, px(1, d).max(1), 0x4848ed);
            let old = SelectObject(dc, pen);
            let font = send(h, 0x31, 0, 0) as H;
            let previous = if font.is_null() {
                NIL
            } else {
                SelectObject(dc, font)
            };
            let mut metrics = [0i32; 20];
            GetTextMetricsW(dc, metrics.as_mut_ptr());
            let height = metrics[0].max(px(12, d));
            let mut points = Vec::with_capacity(128);
            for &(first, last) in &s.marks {
                let Some(p) = pos(h, first, rich) else {
                    continue;
                };
                if p.y > area.b || p.y < -height || p.x > area.r {
                    continue;
                }
                let right = match pos(h, last, rich) {
                    Some(q) if q.y == p.y && q.x > p.x => q.x,
                    _ => {
                        let Some(end) = pos(h, last.saturating_sub(1), rich) else {
                            continue;
                        };
                        if end.y != p.y || end.x < p.x {
                            continue;
                        }
                        let mut size = Point::default();
                        GetTextExtentPoint32W(dc, [b'n' as u16].as_ptr(), 1, &mut size);
                        end.x + size.x.max(2)
                    }
                };
                let y = p.y + height - 2;
                let step = px(2, d).max(2);
                points.clear();
                let mut x = p.x.max(0);
                while x <= right.min(area.r) {
                    points.push(Point {
                        x,
                        y: y + if points.len() % 2 == 0 { 0 } else { 1 },
                    });
                    x += step;
                }
                if points.len() > 1 {
                    Polyline(dc, points.as_ptr(), points.len() as _);
                }
            }
            if !previous.is_null() {
                SelectObject(dc, previous);
            }
            SelectObject(dc, old);
            DeleteObject(pen);
            if output.is_null() {
                ReleaseDC(h, dc);
            }
        }
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn unicode_word_offsets() {
        let s = "🌿 Превет, world!";
        assert_eq!(super::word_at(s, 4), Some(((3, 9), "Превет")));
        assert_eq!(super::word_at(s, 9), Some(((3, 9), "Превет")));
        assert_eq!(super::word_at(s, 10), None);
        assert_eq!(super::word_at(s, 15), Some(((11, 16), "world")));
        assert_eq!(super::word_at("", 0), None);
        assert_eq!(super::word_at("don't", 3), Some(((0, 5), "don't")));
        assert_eq!(super::word_at("кто-то", 5), Some(((0, 6), "кто-то")));
        assert_eq!(super::word_at("🌿 kick--off", 10), Some(((9, 12), "off")));
        assert_eq!(
            super::word_at("\u{2018}isn\u{2019}t\u{2019}", 5),
            Some(((1, 6), "isn\u{2019}t"))
        );
    }
}
