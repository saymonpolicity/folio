use crate::{app::App, dialogs, popup::Cmd, search, ui::Hit, win::*};
use std::ops::Range;
pub fn bounds(s: &str, sel: (u32, u32)) -> Range<usize> {
    let (mut a, mut b) = (s.len(), s.len());
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= sel.0 && a == s.len() {
            a = i
        }
        if n >= sel.1 {
            b = i;
            break;
        }
        n += c.len_utf16() as u32
    }
    a.min(b)..b
}
fn strip_prefix(s: &str) -> &str {
    for p in [
        "###### ", "##### ", "#### ", "### ", "## ", "# ", "- [ ] ", "- [x] ", "- ", "* ", "+ ",
        "> ",
    ] {
        if let Some(t) = s.strip_prefix(p) {
            return t;
        }
    }
    if let Some((n, t)) = s.split_once(". ") {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return t;
        }
    }
    s
}
pub fn markup(s: &str, sel: (u32, u32), cmd: Cmd) -> Option<((u32, u32), String, (u32, u32))> {
    let r = bounds(s, sel);
    let t = &s[r.clone()];
    let u = |v: &str| v.encode_utf16().count() as u32;
    match cmd {
        Cmd::Bold | Cmd::Italic | Cmd::Strike => {
            // A RichEdit selection may include the hidden opening and/or closing
            // delimiter. Resolve both sides against the same source, then toggle
            // the emphasis bit, not an arbitrary '*' from a '**' pair.
            let (symbol, flag, limit) = match cmd {
                Cmd::Bold => (b'*', 2, 3),
                Cmd::Italic => (b'*', 1, 3),
                _ => (b'~', 2, 2),
            };
            let bytes = s.as_bytes();
            let mut a = r.start;
            let mut b = r.end;
            while a < b && bytes[a] == symbol {
                a += 1
            }
            while b > a && bytes[b - 1] == symbol {
                b -= 1
            }
            let l = s[..a].bytes().rev().take_while(|c| *c == symbol).count();
            let rcount = s[b..].bytes().take_while(|c| *c == symbol).count();
            let n = l.min(rcount);
            if n > 0
                && n <= limit
                && (symbol != b'~' || n == 2)
                && a - n <= r.start
                && b + n >= r.end
            {
                let old = &s[a..b];
                let new = n ^ flag;
                let tags = String::from_utf8(vec![symbol; new]).unwrap();
                let x = u(&s[..a - n]);
                let left = x + new as u32;
                Some((
                    (x, x + u(old) + 2 * n as u32),
                    format!("{tags}{old}{tags}"),
                    (left, left + u(old)),
                ))
            } else {
                let tags = String::from_utf8(vec![symbol; flag]).unwrap();
                Some((
                    sel,
                    format!("{tags}{t}{tags}"),
                    (sel.0 + flag as u32, sel.1 + flag as u32),
                ))
            }
        }
        Cmd::List(_) | Cmd::Heading(_) | Cmd::Clear => {
            let start = s[..r.start].rfind('\n').map_or(0, |i| i + 1);
            let end = if r.end > r.start && s[..r.end].ends_with("\r\n") {
                r.end - 2
            } else {
                s[r.end..].find("\r\n").map_or(s.len(), |i| r.end + i)
            };
            let line = &s[start..end.max(start)];
            let mut out = String::new();
            let mut fenced = cmd == Cmd::Clear
                && s[..start]
                    .split("\r\n")
                    .filter(|r| r.starts_with("```"))
                    .count()
                    % 2
                    == 1;
            for (j, original) in line.split("\r\n").enumerate() {
                if j > 0 {
                    out.push_str("\r\n")
                }
                if cmd == Cmd::Clear && (fenced || original.starts_with("```")) {
                    if original.starts_with("```") {
                        fenced = !fenced;
                    }
                    out.push_str(original);
                    continue;
                }
                let no_prefix = strip_prefix(original);
                let prefix = match cmd {
                    Cmd::Heading(n) if n < 6 => format!("{} ", "#".repeat(n + 1)),
                    Cmd::List(0) => "- ".into(),
                    Cmd::List(1) => format!("{}. ", j + 1),
                    Cmd::List(2) => "- [ ] ".into(),
                    Cmd::List(3) => "> ".into(),
                    _ => String::new(),
                };
                if !original.starts_with(&prefix) {
                    out.push_str(&prefix)
                }
                if cmd == Cmd::Clear {
                    crate::rich::clear_emphasis(no_prefix, &mut out);
                } else {
                    out.push_str(no_prefix)
                }
            }
            let a = u(&s[..start]);
            let b = a + u(&out);
            Some((
                (a, a + u(line)),
                out,
                if sel.0 == sel.1 { (b, b) } else { (a, b) },
            ))
        }
        _ => None,
    }
}
impl App {
    pub fn open_find(&mut self, replace_mode: bool) {
        if self.settings {
            self.settings = false;
            self.reflow();
            self.caption();
        }
        if self.panel.is_null() {
            self.panel = create(
                0,
                PANEL,
                "",
                WS_CHILD | 0x06000000,
                Rc::default(),
                self.h,
                102,
            );
            if self.panel.is_null() {
                error(
                    self.h,
                    self.tr(
                        "Не удалось открыть панель поиска.",
                        "Could not open the search panel.",
                    ),
                );
                return;
            }
            for i in 0..2 {
                let c = create(
                    0,
                    "EDIT",
                    "",
                    WS_CHILD | 0x10080,
                    Rc::default(),
                    self.panel,
                    103 + i,
                );
                if c.is_null() {
                    error(
                        self.h,
                        self.tr(
                            "Не удалось создать поле поиска.",
                            "Could not create the search input.",
                        ),
                    );
                    return;
                }
                dark_control(c, self.dark);
                send(c, WM_SETFONT, self.ui_font as _, 1);
                send(c, EM_LIMITTEXT, 16384, 0);
                let ph = if i == 0 {
                    self.tr("Найти", "Find")
                } else {
                    self.tr("Заменить на", "Replace with")
                };
                send(c, 0x1501, 1, wide(ph).as_ptr() as _);
                if i == 0 {
                    self.find = c
                } else {
                    self.sub = c
                }
            }
        }
        let h = self.edit();
        let (a, b) = selection(h);
        if b > a && b - a <= 16384 {
            let content = text(h);
            let piece = &content[bounds(&content, (a, b))];
            if !piece.contains(['\r', '\n']) {
                set_text(self.find, piece);
            }
        }
        if !self.searching {
            self.motion(3, 0)
        }
        self.searching = true;
        self.replacing = replace_mode;
        let name = if replace_mode {
            self.tr("Найти и заменить", "Find and replace")
        } else {
            self.tr("Найти", "Find")
        };
        set_text(self.panel, name);
        self.hot = Hit::None;
        self.reflow();
        focus(self.find);
        send(self.find, EM_SETSEL, 0, -1);
    }
    pub fn close_find(&mut self) {
        self.searching = false;
        self.replacing = false;
        self.hot = Hit::None;
        self.reflow();
        focus(self.edit());
    }
    pub fn find_next(&mut self, backwards: bool) {
        let needle = text(self.find);
        if needle.is_empty() {
            self.open_find(self.replacing);
            return;
        }
        let h = self.edit();
        let opt = search::Options {
            case_sensitive: self.prefs.match_case,
            wrap: self.prefs.cycle,
            backwards,
        };
        if let Some((a, b)) = search::find(&text(h), &needle, selection(h), opt) {
            select(h, a, b);
            self.status()
        } else {
            self.notice(self.tr("Совпадений нет", "No matches found").into());
        }
    }
    pub fn replace_match(&mut self, all: bool) {
        let h = self.edit();
        let needle = text(self.find);
        if needle.is_empty() {
            focus(self.find);
            return;
        }
        let replacement = text(self.sub);
        let data = text(h);
        let sel = selection(h);
        if all {
            match search::try_replace_all(&data, &needle, &replacement, self.prefs.match_case) {
                Ok((res, n)) => {
                    if n > 0 {
                        send(h, EM_SETSEL, 0, -1);
                        replace(h, &res);
                        select(h, 0, 0);
                        self.changed(h)
                    }
                    self.notice(format!("{}: {n}", self.tr("Заменено", "Replaced")))
                }
                Err(e) => error(self.h, crate::locale::describe(&e, self.ru)),
            }
        } else {
            if search::matches(&data, &needle, sel, self.prefs.match_case) {
                replace(h, &replacement);
                self.changed(h)
            }
            self.find_next(false)
        }
    }
    pub fn notice(&mut self, t: String) {
        self.flash = Some(t);
        dirty(self.h, self.layout.status);
        unsafe {
            SetTimer(self.h, 3, 2300, NIL);
        }
    }
    pub fn goto(&mut self) {
        let h = self.edit();
        let raw = text(h);
        let caret = selection(h).1;
        let n = raw[..bounds(&raw, (caret, caret)).start]
            .bytes()
            .filter(|&x| x == 10)
            .count()
            + 1;
        let query = dialogs::input(
            self.h,
            self.tr("Переход на строку", "Go to line"),
            self.tr("Номер строки:", "Line number:"),
            &n.to_string(),
            true,
            self.dark,
            self.ru,
        );
        if let Some(q) = query {
            if let Some(line) = q.parse::<usize>().ok().filter(|&n| n > 0) {
                let offset = if line == 1 {
                    Some(0)
                } else {
                    raw.match_indices('\n').nth(line - 2).map(|(i, _)| i + 1)
                };
                if let Some(k) = offset {
                    let p = raw[..k].encode_utf16().count() as u32;
                    select(h, p, p);
                    focus(h);
                    self.status();
                    return;
                }
            }
            error(
                self.h,
                self.tr(
                    "Номер строки за пределами документа.",
                    "The line number is outside the document.",
                ),
            );
        }
        focus(h)
    }
    pub fn format(&mut self, cmd: Cmd) {
        let i = self.active();
        let h = self.edit();
        if h.is_null() || self.settings {
            return;
        }
        if !crate::rich::is_formatted(h) {
            // The toolbar, accelerators and queued menu commands share this guard.
            // The explicit Markdown choice never replays the formatting command.
            self.prompt_markdown(match cmd {
                Cmd::Heading(_) => Hit::Heading,
                Cmd::List(_) => Hit::List,
                Cmd::Bold => Hit::Bold,
                Cmd::Italic => Hit::Italic,
                Cmd::Strike => Hit::Strike,
                Cmd::Link => Hit::Link,
                Cmd::Table | Cmd::Image => Hit::Table,
                _ => Hit::ClearFormat,
            });
            return;
        }
        if !self.snapshot(i) {
            return;
        }
        let sel = selection(h);
        let s = text(h);
        let t = &s[bounds(&s, sel)];
        if let Some((cut, insert, highlight)) = markup(&s, sel, cmd) {
            select(h, cut.0, cut.1);
            replace(h, &insert);
            select(h, highlight.0, highlight.1);
        } else {
            match cmd {
                Cmd::Link => {
                    if let Some(url) = dialogs::input(
                        self.h,
                        self.tr("Вставить ссылку", "Insert link"),
                        self.tr("Адрес ссылки:", "URL:"),
                        "https://",
                        false,
                        self.dark,
                        self.ru,
                    ) {
                        if url.trim().is_empty() {
                            return;
                        }
                        let name = if t.is_empty() { url.as_str() } else { t };
                        replace(h, &format!("[{name}]({})", url.replace(')', "%29")));
                    } else {
                        return;
                    }
                }
                Cmd::Image => {
                    if let Some(path) = pick_file(self.h, false, None, self.ru, false, true) {
                        let alt = if t.is_empty() {
                            path.file_stem().and_then(|v| v.to_str()).unwrap_or("Image")
                        } else {
                            t
                        };
                        replace(
                            h,
                            &format!("![{alt}](<{}>)", path.to_string_lossy().replace('\\', "/")),
                        );
                    } else {
                        return;
                    }
                }
                Cmd::Table => {
                    let at = bounds(&s, sel);
                    let before = &s[..at.start];
                    let after = &s[at.end..];
                    let lead = if before.is_empty()
                        || before.ends_with("\n\r\n")
                        || before.ends_with("\n\n")
                    {
                        ""
                    } else if before.ends_with('\n') {
                        "\r\n"
                    } else {
                        "\r\n\r\n"
                    };
                    let table = if self.ru {
                        "| Столбец 1 | Столбец 2 | Столбец 3 |\r\n| --- | --- | --- |\r\n|  |  |  |\r\n|  |  |  |\r\n"
                    } else {
                        "| Column 1 | Column 2 | Column 3 |\r\n| --- | --- | --- |\r\n|  |  |  |\r\n|  |  |  |\r\n"
                    };
                    let trail =
                        if after.is_empty() || after.starts_with("\r\n") || after.starts_with('\n')
                        {
                            ""
                        } else {
                            "\r\n"
                        };
                    replace(h, &format!("{lead}{table}{trail}"));
                }
                _ => return,
            }
        }
        let i = self.active();
        self.pages[i].md = true;
        self.docs.tabs[i].markdown = if crate::rich::is_formatted(h) { 2 } else { 1 };
        self.style_control(h);
        self.changed(h);
        focus(h);
        redraw(self.h)
    }
    pub fn toggle_wrap(&mut self) {
        let active = self.active();
        if !self.capture_all() {
            return;
        }
        self.prefs.wrap = !self.prefs.wrap;
        let old = self.edit();
        self.pages[active].h = NIL;
        if !self.load_editor(active) {
            self.pages[active].h = old;
            self.prefs.wrap = !self.prefs.wrap;
            return;
        }
        unsafe {
            DestroyWindow(old);
        }
        for (j, p) in self.pages.iter_mut().enumerate() {
            if j != active && !p.h.is_null() {
                unsafe {
                    DestroyWindow(p.h);
                }
                p.h = NIL
            }
        }
        self.reflow();
        if !self.settings {
            focus(self.edit())
        }
        self.schedule()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_surrogate_pair() {
        assert_eq!(&"ё🌨!"[bounds("ё🌨!", (1, 3))], "🌨");
    }
    #[test]
    fn toggle() {
        let (_, s, sel) = markup("x🙂 y", (1, 3), Cmd::Bold).unwrap();
        assert_eq!(s, "**🙂**");
        assert_eq!(sel, (3, 5));
        let (r, s, _) = markup("x**🙂** y", sel, Cmd::Bold).unwrap();
        assert_eq!(r, (1, 7));
        assert_eq!(s, "🙂");
    }
    #[test]
    fn combine_bold_italic_preserving_markers() {
        let s = "**Пример**";
        for sel in [(2, 8), (0, 8), (2, 10), (0, 10)] {
            let (cut, repl, pick) = markup(s, sel, Cmd::Italic).unwrap();
            assert_eq!(cut, (0, 10));
            assert_eq!(repl, "***Пример***");
            assert_eq!(pick, (3, 9));
        }
        let (_, x, pick) = markup("***Пример***", (3, 9), Cmd::Bold).unwrap();
        assert_eq!(x, "*Пример*");
        assert_eq!(pick, (1, 7));
        let (_, x, _) = markup("***Пример***", (0, 12), Cmd::Italic).unwrap();
        assert_eq!(x, "**Пример**");
    }
    #[test]
    fn lines() {
        let (_, s, sel) = markup("а\r\nб\r\nв", (0, 6), Cmd::List(1)).unwrap();
        assert_eq!(s, "1. а\r\n2. б");
        assert_eq!(sel, (0, 10));
    }
}
